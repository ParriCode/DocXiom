//! Persistent configuration shared by the CLI.
//!
//! The singleton loads TOML once. Callers hold a write lock while applying a
//! change: validate the input, update memory, then save. Failed saves restore
//! the previous in-memory state. Repository inspection never changes Git files.
//!
//! The configuration file is relative to the process working directory.
//! Locking coordinates threads in this process; concurrent CLI writers are
//! not supported yet.
//!
//! On disk, all entries use `[[repositories]]`; `knowledge_base = true`
//! marks the knowledge repository. Loading separates that path from code
//! repositories; [`DocxiomConfig::save`] reconstructs the marked entry.

use crate::git::repository_root;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{OnceLock, RwLock},
};

static CONFIG: OnceLock<Result<RwLock<DocxiomConfig>, io::Error>> = OnceLock::new();

/// Code repositories and a separate knowledge repository path.
///
/// Prefer [`Self::load_config`] to direct Serde deserialization: loading also
/// records the save destination and separates the knowledge repository.
/// Public fields can be edited directly, but doing so bypasses the validation
/// and rollback performed by [`Self::add_repository`] and [`Self::set_database`].
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DocxiomConfig {
    /// Optional external agent. Loading settings never runs the script.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<crate::agent::AgentConfig>,
    /// Code sources in registration order, excluding the knowledge repository.
    #[serde(default, rename = "repositories")]
    pub git_repositories: Vec<Repository>,
    /// Knowledge repository root, absent until one is selected.
    #[serde(skip)]
    pub git_knowledge_database: Option<PathBuf>,
    #[serde(skip)]
    config_path: PathBuf,
    #[serde(skip)]
    knowledge_name: Option<String>,
}

impl DocxiomConfig {
    /// Return the process-wide configuration, loaded on first access.
    ///
    /// Callers acquire a read lock to inspect state or a write lock to change
    /// and save it. Initialization failures are cached until process exit.
    ///
    /// # Errors
    ///
    /// Returns the cached read or TOML decoding error if initialization fails.
    pub fn instance() -> Result<&'static RwLock<Self>, &'static io::Error> {
        CONFIG
            .get_or_init(|| Self::load_config(".docxiom/config.toml").map(RwLock::new))
            .as_ref()
    }

    /// Read and deserialize configuration, creating an empty file if absent.
    ///
    /// Missing parent directories are created before initializing the file.
    /// Existing files are never truncated during loading.
    /// Paths in the file are retained as written; loading does not invoke Git
    /// or verify repository existence. Before splitting roles, both loaders reject
    /// duplicate paths, blank names, empty paths and multiple knowledge markers
    /// with [`io::ErrorKind::InvalidData`].
    ///
    /// # Errors
    ///
    /// Returns file access or TOML decoding errors.
    /// TOML errors include the file path and line when available. Input values are omitted.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use docxiom::config::DocxiomConfig;
    ///
    /// let config = DocxiomConfig::load_config(".docxiom/config.toml")?;
    /// for repository in &config.git_repositories {
    ///     println!("{}: {}", repository.name, repository.path.display());
    /// }
    /// # Ok::<(), std::io::Error>(())
    /// ```
    pub fn load_config(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = path.as_ref();
        let contents = match fs::read_to_string(path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if let Some(parent) = path
                    .parent()
                    .filter(|parent| !parent.as_os_str().is_empty())
                {
                    fs::create_dir_all(parent).map_err(|error| {
                        file_error("create configuration directory", parent, error)
                    })?;
                }
                match OpenOptions::new().write(true).create_new(true).open(path) {
                    Ok(_) => String::new(),
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                        fs::read_to_string(path)
                            .map_err(|error| file_error("read configuration file", path, error))?
                    }
                    Err(error) => return Err(file_error("create configuration file", path, error)),
                }
            }
            Err(error) => return Err(file_error("read configuration file", path, error)),
        };
        Self::parse_config(path, &contents)
    }

    /// Read an existing configuration without creating files during a scan.
    ///
    /// # Errors
    /// Returns an error for missing, unreadable or malformed configuration.
    pub fn read_existing(path: &Path) -> io::Result<Self> {
        let contents =
            fs::read_to_string(path).map_err(|e| file_error("read configuration file", path, e))?;
        Self::parse_config(path, &contents)
    }

    fn parse_config(path: &Path, contents: &str) -> io::Result<Self> {
        let mut config: Self = toml::from_str(contents).map_err(|error| {
            // The default TOML diagnostic can quote secrets from the input.
            let location = error.span().and_then(|span| contents.get(..span.start))
                .map(|before| format!(" at line {}", before.bytes().filter(|&b| b == b'\n').count() + 1))
                .unwrap_or_default();
            io::Error::new(io::ErrorKind::InvalidData, format!(
                "configuration file '{}' has invalid TOML or incompatible configuration values{location}. Check syntax and field types.", path.display()
            ))
        })?;
        config.config_path = path.to_owned();
        config.validate()?;
        if let Some(index) = config
            .git_repositories
            .iter()
            .position(|r| r.knowledge_base)
        {
            let knowledge = config.git_repositories.remove(index);
            config.git_knowledge_database = Some(knowledge.path);
            config.knowledge_name = Some(knowledge.name);
        }
        Ok(config)
    }

    /// Check the full list in its on-disk form before separating or writing roles.
    fn validate(&self) -> io::Result<()> {
        if let Some(agent) = &self.agent {
            agent.validate()?;
        }
        let invalid = |reason: &str| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "invalid configuration '{}': {reason}",
                    self.config_path.display()
                ),
            )
        };
        let mut paths = HashSet::new();
        let mut marked = false;
        for repo in &self.git_repositories {
            if repo.knowledge_base && marked {
                return Err(invalid(
                    "multiple knowledge bases. Keep knowledge_base = true on only one repository",
                ));
            }
            marked |= repo.knowledge_base;
            if repo.name.trim().is_empty() || repo.path.as_os_str().is_empty() {
                return Err(invalid("each repository needs a non-empty name and path"));
            }
            if !paths.insert(&repo.path) {
                return Err(invalid(
                    "duplicate repository path. Keep one entry per repository",
                ));
            }
        }
        Ok(())
    }

    /// Validate and persist one agent setting without launching the script.
    /// Paths are stored as absolute paths. `instructions default` restores
    /// the bundled policy without touching the previous file.
    ///
    /// # Errors
    /// Rejects unknown settings, invalid files and nonpositive timeouts.
    /// A failed save restores the previous agent settings.
    pub fn set_agent_option(&mut self, option: &str, value: &std::ffi::OsStr) -> io::Result<()> {
        use crate::agent::AgentConfig;
        let mut agent = self.agent.clone().unwrap_or_default();
        match option {
            "script" => agent.script = AgentConfig::script_path(Path::new(value))?,
            "instructions" if value == "default" => agent.instructions = "default".into(),
            "instructions" => agent.instructions = AgentConfig::policy_path(Path::new(value))?,
            "timeout" => {
                agent.timeout = value
                    .to_str()
                    .and_then(|s| s.parse::<u64>().ok())
                    .filter(|&n| n > 0 && n <= i64::MAX as u64)
                    .ok_or_else(|| {
                        io::Error::new(
                            io::ErrorKind::InvalidInput,
                            "agent timeout requires a positive whole number of seconds",
                        )
                    })?
            }
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "expected agent script, instructions, timeout or show",
                ));
            }
        }
        self.update_and_save(|config| config.agent = Some(agent))
    }

    /// Register a local Git repository and persist the updated configuration.
    ///
    /// The repository root becomes its canonical path and directory name
    /// becomes its display name. Duplicate roots are rejected before mutation.
    /// A working-tree subdirectory is accepted and resolved to its root.
    /// The current knowledge repository also counts as already registered.
    /// Git must be available on PATH. Remotes are not contacted or cloned.
    ///
    /// # Errors
    ///
    /// Returns Git, path, duplicate-registration, or persistence errors.
    /// A failed save restores the previous in-memory configuration.
    pub fn add_repository(&mut self, path: impl AsRef<Path>) -> io::Result<()> {
        let root = repository_root(path.as_ref())?;
        if self.git_knowledge_database.as_ref() == Some(&root)
            || self.git_repositories.iter().any(|repo| repo.path == root)
        {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "repository already registered",
            ));
        }
        let name = repository_name(&root)?;
        self.update_and_save(move |config| {
            config.git_repositories.push(Repository {
                name,
                path: root,
                knowledge_base: false,
            });
        })
    }

    /// Select the single knowledge repository, registering it when necessary.
    ///
    /// The selected root is removed from the code repository vector. The old
    /// knowledge repository becomes a code repository when replaced.
    /// Returns false and emits a warning if the root is already selected,
    /// without writing the file. Returns true when configuration changes.
    /// Switching to a registered repository emits a warning after saving.
    /// Markdown content validation is deferred to a later implementation.
    /// The path must belong to a local working tree and Git must be on PATH.
    ///
    /// # Errors
    ///
    /// Returns Git, path, or persistence errors.
    /// A failed save restores both the previous repository vector and knowledge
    /// path. Warnings describing a switch are emitted only after saving.
    pub fn set_database(&mut self, path: impl AsRef<Path>) -> io::Result<bool> {
        let root = repository_root(path.as_ref())?;
        if self.git_knowledge_database.as_ref() == Some(&root) {
            tracing::warn!(
                "Knowledge database '{}' is already selected; configuration unchanged.",
                root.display()
            );
            return Ok(false);
        }
        let previous = self.git_knowledge_database.clone();
        let position = self
            .git_repositories
            .iter()
            .position(|repo| repo.path == root);
        let selected = root.clone();
        let selected_name = repository_name(&root)?;
        let old = self.knowledge_entry()?;
        self.update_and_save(move |config| {
            config.knowledge_name = Some(match position {
                Some(index) => config.git_repositories.remove(index).name,
                None => selected_name,
            });
            config.git_knowledge_database = Some(root);
            if let Some(mut old) = old {
                old.knowledge_base = false;
                config.git_repositories.push(old);
            }
        })?;
        if let (Some(_), Some(previous)) = (position, previous) {
            tracing::warn!(
                "Knowledge database changed from '{}' to registered repository '{}'; the previous repository is no longer the knowledge base.",
                previous.display(),
                selected.display()
            );
        }
        Ok(true)
    }

    /// Apply a validated operation and restore memory if persistence fails.
    fn update_and_save(&mut self, update: impl FnOnce(&mut Self)) -> io::Result<()> {
        let previous = self.clone();
        update(self);
        if let Err(error) = self.save() {
            *self = previous;
            return Err(error);
        }
        Ok(())
    }

    fn knowledge_entry(&self) -> io::Result<Option<Repository>> {
        let Some(path) = &self.git_knowledge_database else {
            return Ok(None);
        };
        let name = match &self.knowledge_name {
            Some(name) => name.clone(),
            None => repository_name(path)?,
        };
        Ok(Some(Repository {
            name,
            path: path.clone(),
            knowledge_base: true,
        }))
    }

    /// Serialize memory to TOML and replace the configuration atomically.
    ///
    /// A temporary file in the same directory is flushed before renaming.
    /// Serialization preserves values, but does not preserve TOML comments.
    /// The destination is the path supplied to [`Self::load_config`]. This
    /// method validates repository entries but cannot restore caller-made edits.
    /// The temporary name uses the `.toml.tmp` extension; an existing temporary
    /// file causes an error rather than being overwritten. Directory metadata
    /// is not synced, so power-loss durability is not guaranteed.
    ///
    /// # Errors
    ///
    /// Returns validation, serialization, temporary-file creation, write, sync, or rename
    /// errors. A failed replacement leaves the original file untouched.
    /// If removing our temporary file also fails, the diagnostic includes both
    /// failures and the error kind reflects the original operation.
    pub fn save(&self) -> io::Result<()> {
        if self.git_repositories.iter().any(|repo| repo.knowledge_base) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "code sources cannot have knowledge_base = true",
            ));
        }
        let mut stored = self.clone();
        if let Some(entry) = self.knowledge_entry()? {
            stored.git_repositories.push(entry);
        }
        stored.validate()?;
        let contents = toml::to_string_pretty(&stored).map_err(|error| {
            io::Error::other(format!(
                "could not serialize configuration for '{}': {error}",
                self.config_path.display()
            ))
        })?;
        let temporary = self.config_path.with_extension("toml.tmp");
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|error| file_error("create temporary configuration file (an existing temporary file may indicate another writer or an interrupted save)", &temporary, error))?;
        let result = (|| {
            file.write_all(contents.as_bytes()).map_err(|error| {
                file_error("write temporary configuration file", &temporary, error)
            })?;
            file.sync_all().map_err(|error| {
                file_error(
                    "flush temporary configuration file to disk",
                    &temporary,
                    error,
                )
            })?;
            drop(file);
            fs::rename(&temporary, &self.config_path)
                .map_err(|error| file_error("replace configuration file", &self.config_path, error))
        })();
        result.map_err(|primary| match fs::remove_file(&temporary) {
            Ok(()) => primary,
            Err(e) if e.kind() == io::ErrorKind::NotFound => primary,
            Err(cleanup) => crate::failure::with_secondary(
                primary,
                format!("could not remove temporary configuration file {temporary:?}"),
                cleanup,
            ),
        })
    }
}

fn repository_name(root: &Path) -> io::Result<String> {
    root.file_name()
        .unwrap_or(root.as_os_str())
        .to_str()
        .map(str::to_owned)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "repository name must be UTF-8"))
}

/// Attach the operation and target path while preserving the OS error kind.
fn file_error(operation: &str, path: &Path, error: io::Error) -> io::Error {
    crate::failure::with_context(error, format!("could not {operation} '{}'", path.display()))
}

/// A local Git root; the knowledge base uses the same representation.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Repository {
    /// Display name, normally derived from the root directory name.
    pub name: String,
    /// Working-tree root, canonicalized when registered through the CLI.
    pub path: PathBuf,
    /// On-disk marker; loaded code repositories have this set to false.
    #[serde(default)]
    pub knowledge_base: bool,
}
