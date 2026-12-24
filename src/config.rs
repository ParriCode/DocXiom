//! Persistent configuration shared by the CLI.
//!
//! Each change validates the input, updates memory and then saves. Failed saves
//! restore the previous in-memory state. Repository inspection never changes Git files.
//!
//! The CLI reads [`CONFIG_PATH`] relative to the process working directory.
//! Progress and metrics are stored beside that file. Concurrent writers are
//! not supported.
//!
//! On disk, all entries use `[[repositories]]`; `knowledge_base = true`
//! marks the knowledge repository. Loading separates that path from code
//! repositories; [`DocxiomConfig::save`] reconstructs the marked entry.

use crate::{
    Result,
    agent::{AgentConfig, EFFORT_RULE, MODEL_RULE, is_effort, is_model_name},
    error::{AgentError, ConfigError, Operation},
    git::repository_root,
    storage::{replace_file, toml_line},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, OpenOptions},
    io,
    path::{Path, PathBuf},
};

/// Configuration file used by the CLI, relative to the working directory.
pub const CONFIG_PATH: &str = ".docxiom/config.toml";

/// One agent setting to change.
#[derive(Debug)]
pub enum AgentOption {
    /// Trusted executable.
    Script(PathBuf),
    /// Policy file, or `default` for the bundled policy.
    Instructions(PathBuf),
    /// Provider model, or `default` to let the provider choose.
    Model(String),
    /// Reasoning effort, or `default` to let the provider choose.
    Effort(String),
    /// Maximum execution time in seconds.
    Timeout(u64),
}

/// Code repositories and a separate knowledge repository path.
///
/// Prefer [`Self::load_config`] to direct Serde deserialization: loading also
/// records the save destination and separates the knowledge repository.
/// Public fields can be edited directly, but doing so bypasses the validation
/// and rollback performed by [`Self::add_repository`] and [`Self::set_database`].
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DocxiomConfig {
    /// Custom progress file. Relative paths resolve from the launching directory.
    /// Use [`Self::state_path`] to apply the default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<PathBuf>,
    /// Optional external agent. Loading settings never runs the script.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentConfig>,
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
    /// # Ok::<(), docxiom::DocXiomError>(())
    /// ```
    pub fn load_config(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        match Self::read_existing(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            result => return result,
        }
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).map_err(|e| {
                Operation::SaveSettings("create configuration directory", parent.into()).failed(e)
            })?;
        }
        match OpenOptions::new().write(true).create_new(true).open(path) {
            Ok(_) => Self::parse_config(path, ""),
            // Another writer may have won the race. Never replace its settings.
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Self::read_existing(path),
            Err(e) => {
                Err(Operation::SaveSettings("create configuration file", path.into()).failed(e))
            }
        }
    }

    /// Read an existing configuration without creating files during a scan.
    ///
    /// # Errors
    /// Returns an error for missing, unreadable or malformed configuration.
    pub fn read_existing(path: &Path) -> Result<Self> {
        let contents =
            fs::read_to_string(path).map_err(|e| Operation::ReadSettings(path.into()).failed(e))?;
        Self::parse_config(path, &contents)
    }

    fn parse_config(path: &Path, contents: &str) -> Result<Self> {
        let mut config: Self = toml::from_str(contents).map_err(|error| {
            // The default TOML diagnostic can quote secrets from the input.
            let line = toml_line(&error, contents);
            ConfigError::Toml {
                location: line.map(|n| format!(" at line {n}")).unwrap_or_default(),
                path: path.to_owned(),
                line,
                source: Box::new(error),
            }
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
    fn validate(&self) -> std::result::Result<(), ConfigError> {
        if let Some(agent) = &self.agent {
            agent.validate()?;
        }
        use ConfigError::Invalid;
        if self
            .state
            .as_ref()
            .is_some_and(|p| p.as_os_str().is_empty())
        {
            return Err(Invalid("state needs a non-empty file path"));
        }
        let mut paths = HashSet::new();
        let mut marked = false;
        for repo in &self.git_repositories {
            if repo.knowledge_base && marked {
                return Err(Invalid(
                    "multiple knowledge bases. Keep knowledge_base = true on only one repository",
                ));
            }
            marked |= repo.knowledge_base;
            if repo.name.trim().is_empty() || repo.path.as_os_str().is_empty() {
                return Err(Invalid("each repository needs a non-empty name and path"));
            }
            if !paths.insert(&repo.path) {
                return Err(Invalid(
                    "duplicate repository path. Keep one entry per repository",
                ));
            }
        }
        Ok(())
    }

    /// Validate and persist one agent setting without launching the script.
    /// Paths are stored as absolute paths. Selecting `default` instructions
    /// restores the bundled policy without touching the previous file.
    ///
    /// # Errors
    /// Rejects invalid files, malformed model or effort names and timeouts that TOML cannot represent or that are zero.
    /// A failed save restores the previous agent settings.
    pub fn set_agent_option(&mut self, option: AgentOption) -> Result<()> {
        let mut agent = self.agent.clone().unwrap_or_default();
        match option {
            AgentOption::Script(path) => agent.script = AgentConfig::script_path(&path)?,
            AgentOption::Instructions(path) if path == Path::new("default") => {
                agent.instructions = path
            }
            AgentOption::Instructions(path) => {
                agent.instructions = AgentConfig::policy_path(&path)?
            }
            AgentOption::Model(name) if name == "default" => agent.model = None,
            AgentOption::Model(name) if is_model_name(&name) => agent.model = Some(name),
            AgentOption::Model(_) => return Err(ConfigError::InvalidOption(MODEL_RULE).into()),
            AgentOption::Effort(level) if level == "default" => agent.effort = None,
            AgentOption::Effort(level) if is_effort(&level) => agent.effort = Some(level),
            AgentOption::Effort(_) => return Err(ConfigError::InvalidOption(EFFORT_RULE).into()),
            AgentOption::Timeout(seconds) if (1..=i64::MAX as u64).contains(&seconds) => {
                agent.timeout = seconds
            }
            AgentOption::Timeout(_) => {
                return Err(ConfigError::InvalidOption(
                    "agent timeout requires a positive whole number of seconds",
                )
                .into());
            }
        }
        self.update_and_save(|config| config.agent = Some(agent))
    }

    /// Return the agent settings if a script has been selected.
    ///
    /// # Errors
    /// Returns [`AgentError::MissingScript`] otherwise.
    pub fn agent_settings(&self) -> Result<&AgentConfig> {
        self.agent
            .as_ref()
            .filter(|a| !a.script.as_os_str().is_empty())
            .ok_or(AgentError::MissingScript.into())
    }

    /// Return the directory of the DocXiom worktree, beside the configuration file.
    pub fn worktree_path(&self) -> PathBuf {
        self.config_path.with_file_name("worktree")
    }

    pub(crate) fn lock_path(&self) -> PathBuf {
        self.config_path.with_file_name("integrate.lock")
    }

    /// Return the directory for review measurements, beside the configuration file.
    pub fn metrics_path(&self) -> PathBuf {
        self.config_path.with_file_name("metrics")
    }

    /// Return the progress file: the configured path, or `state.toml` beside
    /// the configuration file. The file may not exist yet.
    pub fn state_path(&self) -> PathBuf {
        self.state
            .clone()
            .unwrap_or_else(|| self.config_path.with_file_name("state.toml"))
    }

    /// Select and persist the progress file. `default` restores `state.toml`
    /// beside the configuration file.
    ///
    /// Stores an absolute path. The file may be absent, but its directory must
    /// exist. Progress is never moved, created or deleted by this method.
    ///
    /// # Errors
    /// Rejects directories, the configuration file, inaccessible directories
    /// and existing files that do not contain valid progress. A failed save
    /// restores the previous location.
    pub fn set_state_path(&mut self, path: &Path) -> Result<()> {
        let selected = if path == Path::new("default") {
            None
        } else {
            Some(self.resolve_state(path)?)
        };
        self.update_and_save(|config| config.state = selected)
    }

    fn resolve_state(&self, path: &Path) -> Result<PathBuf> {
        let failed = |e| Operation::StateLocation.failed(e);
        let resolved = match fs::canonicalize(path) {
            Ok(existing) => existing,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let name = path
                    .file_name()
                    .ok_or(ConfigError::StatePath("The path has no file name."))?;
                let parent = path
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or(Path::new("."));
                return Ok(fs::canonicalize(parent).map_err(failed)?.join(name));
            }
            Err(e) => return Err(failed(e)),
        };
        if !fs::metadata(&resolved).map_err(failed)?.is_file() {
            return Err(ConfigError::StatePath("The path is not a regular file.").into());
        }
        // An empty configuration file would otherwise pass as empty progress.
        if fs::canonicalize(&self.config_path).is_ok_and(|config| config == resolved) {
            return Err(ConfigError::StatePath("The path is the configuration file.").into());
        }
        // Integrations replace this file, so never accept unrelated content.
        crate::state::State::load(&resolved)?;
        Ok(resolved)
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
    pub fn add_repository(&mut self, path: impl AsRef<Path>) -> Result<()> {
        let root = repository_root(path.as_ref())?;
        if self.git_knowledge_database.as_ref() == Some(&root)
            || self.git_repositories.iter().any(|repo| repo.path == root)
        {
            return Err(ConfigError::DuplicateRepository.into());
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
    pub fn set_database(&mut self, path: impl AsRef<Path>) -> Result<bool> {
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
    fn update_and_save(&mut self, update: impl FnOnce(&mut Self)) -> Result<()> {
        let previous = self.clone();
        update(self);
        if let Err(error) = self.save() {
            *self = previous;
            return Err(error);
        }
        Ok(())
    }

    fn knowledge_entry(&self) -> Result<Option<Repository>> {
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
    pub fn save(&self) -> Result<()> {
        if self.git_repositories.iter().any(|repo| repo.knowledge_base) {
            return Err(
                ConfigError::Invalid("code sources cannot have knowledge_base = true").into(),
            );
        }
        let mut stored = self.clone();
        if let Some(entry) = self.knowledge_entry()? {
            stored.git_repositories.push(entry);
        }
        stored.validate()?;
        let contents = toml::to_string_pretty(&stored).map_err(ConfigError::Serialize)?;
        replace_file(&self.config_path, &contents, Operation::SaveSettings)
    }
}

fn repository_name(root: &Path) -> Result<String> {
    root.file_name()
        .unwrap_or(root.as_os_str())
        .to_str()
        .map(str::to_owned)
        .ok_or_else(|| ConfigError::Invalid("repository name must be UTF-8").into())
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
