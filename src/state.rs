//! Persistent progress per source repository and branch.
//!
//! The state file records the last commit whose documentation was integrated
//! successfully. Reading a commit is not enough to mark it as processed.
//! Scans only read this file. [`State::advance`] is the single writer and must
//! run after an integration succeeds, never after a failure or pending review.
//!
//! ```toml
//! [[sources]]
//! repository = "/path/to/code"
//! branch = "develop"
//! last_processed_commit = "0123456789abcdef0123456789abcdef01234567"
//! ```

use crate::{
    DocXiomError, Result,
    error::{GitDetail, GitError, Operation, StateError},
    git,
    storage::{replace_file, toml_line},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
};

/// Last successfully processed commit of one source branch.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Progress {
    /// Canonical root of the source working tree.
    pub repository: PathBuf,
    /// Local branch name without the `refs/heads/` prefix.
    pub branch: String,
    /// Full commit ID. Abbreviations and revision names could change meaning.
    pub last_processed_commit: String,
}

/// Validated contents of one state file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sources: Vec<Progress>,
}

impl State {
    /// Read progress without creating or changing files.
    ///
    /// A missing or empty file means that no source has been processed yet.
    ///
    /// # Errors
    /// Returns an error for unreadable files, invalid TOML, unknown fields,
    /// relative repository paths, abbreviated commits or repeated branches.
    pub fn load(path: &Path) -> Result<Self> {
        let contents = match fs::read_to_string(path) {
            Ok(contents) => contents,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(Operation::ReadState(path.into()).failed(e)),
        };
        let state: Self = toml::from_str(&contents).map_err(|error| {
            let line = toml_line(&error, &contents);
            StateError::Toml {
                location: line.map(|n| format!(" at line {n}")).unwrap_or_default(),
                source: Box::new(error),
            }
        })?;
        state.validate()?;
        Ok(state)
    }

    /// Entries in file order.
    pub fn sources(&self) -> &[Progress] {
        &self.sources
    }

    /// Find the saved commit for a canonical repository root and branch.
    ///
    /// Returns `None` before the first successful integration. The commit may
    /// no longer belong to the branch. Use [`Self::baseline`] before comparing.
    pub fn last_processed(&self, repository: &Path, branch: &str) -> Option<&str> {
        self.sources
            .iter()
            .find(|p| p.repository == repository && p.branch == branch)
            .map(|p| p.last_processed_commit.as_str())
    }

    /// Return the saved commit of a canonical repository root after checking that `tip` still descends from it.
    ///
    /// # Errors
    /// Returns [`StateError::Diverged`] if history was rewritten or the commit
    /// is no longer available. Git failures are propagated.
    pub fn baseline(&self, repository: &Path, branch: &str, tip: &str) -> Result<Option<&str>> {
        let Some(commit) = self.last_processed(repository, branch) else {
            return Ok(None);
        };
        if !contains(repository, commit, tip)? {
            return Err(StateError::Diverged.into());
        }
        Ok(Some(commit))
    }

    /// Record the sources completed by one successful integration.
    ///
    /// Rereads the file, checks every entry and replaces the file once, so
    /// either all sources advance or none do. Repeating recorded progress does
    /// not write. Concurrent writers are not supported.
    ///
    /// # Errors
    /// Rejects commits outside the named branch and commits that do not descend
    /// from the saved one. Read, Git and write failures leave the file unchanged.
    pub fn advance(path: &Path, completed: &[Progress]) -> Result<Self> {
        let mut state = Self::load(path)?;
        let previous = state.clone();
        for entry in completed {
            let mut entry = entry.clone();
            entry.validate()?;
            entry.repository = git::repository_root(&entry.repository)?;
            entry.check_branch()?;
            let (root, commit) = (&entry.repository, &entry.last_processed_commit);
            match state
                .sources
                .iter_mut()
                .find(|p| p.repository == *root && p.branch == entry.branch)
            {
                Some(saved) => {
                    if !contains(root, &saved.last_processed_commit, commit)? {
                        return Err(StateError::Diverged.into());
                    }
                    *saved = entry;
                }
                None => state.sources.push(entry),
            }
        }
        if state != previous {
            let contents = toml::to_string_pretty(&state).map_err(StateError::Serialize)?;
            replace_file(path, &contents, Operation::SaveState)?;
        }
        Ok(state)
    }

    fn validate(&self) -> std::result::Result<(), StateError> {
        let mut seen = HashSet::new();
        for entry in &self.sources {
            entry.validate()?;
            if !seen.insert((&entry.repository, &entry.branch)) {
                return Err(StateError::Invalid(
                    "Keep one entry per repository and branch.",
                ));
            }
        }
        Ok(())
    }
}

impl Progress {
    /// Check that the commit still belongs to its branch.
    pub(crate) fn check_branch(&self) -> Result<()> {
        let branch = format!("refs/heads/{}", self.branch);
        if !contains(&self.repository, &self.last_processed_commit, &branch)? {
            return Err(StateError::OutsideBranch.into());
        }
        Ok(())
    }

    fn validate(&self) -> std::result::Result<(), StateError> {
        if !self.repository.is_absolute() {
            return Err(StateError::Invalid(
                "Each repository needs an absolute path.",
            ));
        }
        if self.branch.trim().is_empty() {
            return Err(StateError::Invalid("Each entry needs a branch name."));
        }
        let commit = &self.last_processed_commit;
        // Git object IDs are SHA-1 or SHA-256.
        if !matches!(commit.len(), 40 | 64) || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(StateError::Invalid(
                "last_processed_commit must be a full commit ID.",
            ));
        }
        Ok(())
    }
}

/// Treat a missing commit as absent from history. Other Git failures still stop the scan.
fn contains(root: &Path, commit: &str, tip: &str) -> Result<bool> {
    match git::commit_id(root, commit) {
        Ok(id) => git::ancestor(root, &id, tip),
        Err(DocXiomError::Git(GitError::Command {
            detail: GitDetail::Revision,
            ..
        })) => Ok(false),
        Err(e) => Err(e),
    }
}
