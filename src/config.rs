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

use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    process::Command,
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
    /// Code sources in registration order, excluding the knowledge repository.
    #[serde(default, rename = "repositories")]
    pub git_repositories: Vec<Repository>,
    /// Knowledge repository root, absent until one is selected.
    #[serde(skip)]
    pub git_knowledge_database: Option<PathBuf>,
    #[serde(skip)]
    config_path: PathBuf,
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
    /// or verify repository existence. Complete validation is a placeholder.
    /// If multiple entries are marked as knowledge bases, the first is selected
    /// and all marked entries are excluded from the code vector.
    ///
    /// # Errors
    ///
    /// Returns file access or TOML decoding errors.
    /// TOML errors include the file path and the parser's diagnostic.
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
        let mut config: Self = toml::from_str(&contents).map_err(|error| {
            io::Error::new(io::ErrorKind::InvalidData, format!(
                "configuration file '{}' has invalid TOML or incompatible configuration values:\n{error}", path.display()
            ))
        })?;
        config.config_path = path.to_owned();
        config.refresh_knowledge_database();
        config.git_repositories.retain(|repo| !repo.knowledge_base);
        config.validate()?;
        Ok(config)
    }

    /// Placeholder for future validation of the complete configuration.
    fn validate(&self) -> io::Result<()> {
        Ok(())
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
        let name = root
            .file_name()
            .unwrap_or(root.as_os_str())
            .to_string_lossy()
            .into_owned();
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
        let registered = self.git_repositories.iter().any(|repo| repo.path == root);
        let selected = root.clone();
        self.update_and_save(move |config| {
            config.git_repositories.retain(|repo| repo.path != root);
            if let Some(old_root) = config.git_knowledge_database.replace(root) {
                let name = old_root
                    .file_name()
                    .unwrap_or(old_root.as_os_str())
                    .to_string_lossy()
                    .into_owned();
                config.git_repositories.push(Repository {
                    name,
                    path: old_root,
                    knowledge_base: false,
                });
            }
        })?;
        if registered {
            if let Some(previous) = previous {
                tracing::warn!(
                    "Knowledge database changed from '{}' to registered repository '{}'; the previous repository is no longer the knowledge base.",
                    previous.display(),
                    selected.display()
                );
            }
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

    /// Extract the first knowledge marker from the on-disk representation.
    fn refresh_knowledge_database(&mut self) {
        self.git_knowledge_database = self
            .git_repositories
            .iter()
            .find(|repo| repo.knowledge_base)
            .map(|repo| repo.path.clone());
    }

    /// Serialize memory to TOML and replace the configuration atomically.
    ///
    /// A temporary file in the same directory is flushed before renaming.
    /// Serialization preserves values, but does not preserve TOML comments.
    /// The destination is the path supplied to [`Self::load_config`]. This
    /// method does not validate public fields or restore caller-made edits.
    /// The temporary name uses the `.toml.tmp` extension; an existing temporary
    /// file causes an error rather than being overwritten. Directory metadata
    /// is not synced, so power-loss durability is not guaranteed.
    ///
    /// # Errors
    ///
    /// Returns serialization, temporary-file creation, write, sync, or rename
    /// errors. A failed replacement leaves the original file untouched.
    pub fn save(&self) -> io::Result<()> {
        let mut stored = self.clone();
        if let Some(path) = &self.git_knowledge_database {
            let name = path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned();
            stored.git_repositories.push(Repository {
                name,
                path: path.clone(),
                knowledge_base: true,
            });
        }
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
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
}

/// Attach the operation and target path while preserving the OS error kind.
fn file_error(operation: &str, path: &Path, error: io::Error) -> io::Error {
    io::Error::new(
        error.kind(),
        format!("could not {operation} '{}': {error}", path.display()),
    )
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

/// Resolve a working-tree root using a read-only Git command.
fn repository_root(path: &Path) -> io::Result<PathBuf> {
    let path = fs::canonicalize(path)?;
    let output = Command::new("git")
        .arg("-C")
        .arg(&path)
        .args(["rev-parse", "--show-toplevel"])
        .output()?;
    if !output.status.success() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "path must belong to a Git working tree",
        ));
    }
    let root = String::from_utf8(output.stdout).map_err(io::Error::other)?;
    fs::canonicalize(root.trim_end_matches(['\r', '\n']))
}
