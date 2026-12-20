//! Persistent configuration shared by the CLI.
//!
//! The singleton loads TOML once. Callers hold a write lock while applying a
//! change: validate the input, update memory, then save. Failed saves restore
//! the previous in-memory state. Repository inspection never changes Git files.
//!
//! The configuration file is relative to the process working directory.
//! Locking coordinates threads in this process; concurrent CLI writers are
//! not supported yet.

use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::{OnceLock, RwLock},
};

static CONFIG: OnceLock<Result<RwLock<DocxiomConfig>, io::Error>> = OnceLock::new();

/// Registered repositories and the derived path of the knowledge repository.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DocxiomConfig {
    #[serde(default, rename = "repositories")]
    pub git_repositories: Vec<Repository>,
    /// Derived from the repository marked as the knowledge base.
    #[serde(skip)]
    pub git_knowledge_database: Option<PathBuf>,
    #[serde(skip)]
    config_path: PathBuf,
}

impl DocxiomConfig {
    /// Return the process-wide configuration, loaded on first access.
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
    ///
    /// # Errors
    ///
    /// Returns file access or TOML decoding errors.
    fn load_config(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = path.as_ref();
        let contents = match fs::read_to_string(path) {
            Ok(contents) => contents,
            //If the file doesn't exists, creates it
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
    ///
    /// # Errors
    ///
    /// Returns Git, path, duplicate-registration, or persistence errors.
    pub fn add_repository(&mut self, path: impl AsRef<Path>) -> io::Result<()> {
        let root = repository_root(path.as_ref())?;
        if self.git_repositories.iter().any(|repo| repo.path == root) {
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
    /// Existing knowledge markers are cleared before selecting the new root.
    /// Returns false and emits a warning if the root is already selected,
    /// without writing the file. Returns true when configuration changes.
    /// Switching to a registered repository emits a warning after saving.
    /// Markdown content validation is deferred to a later implementation.
    ///
    /// # Errors
    ///
    /// Returns Git, path, or persistence errors.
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
        let name = root
            .file_name()
            .unwrap_or(root.as_os_str())
            .to_string_lossy()
            .into_owned();
        self.update_and_save(move |config| {
            for repository in &mut config.git_repositories {
                repository.knowledge_base = false;
            }
            if let Some(repository) = config
                .git_repositories
                .iter_mut()
                .find(|repo| repo.path == root)
            {
                repository.knowledge_base = true;
            } else {
                config.git_repositories.push(Repository {
                    name,
                    path: root,
                    knowledge_base: true,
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
        self.refresh_knowledge_database();
        if let Err(error) = self.save() {
            *self = previous;
            return Err(error);
        }
        Ok(())
    }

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
    ///
    /// # Errors
    ///
    /// Returns serialization or filesystem errors. Before replacement fails,
    /// the original configuration remains untouched.
    fn save(&self) -> io::Result<()> {
        let contents = toml::to_string_pretty(self).map_err(|error| {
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
    pub name: String,
    pub path: PathBuf,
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
