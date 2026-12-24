//! Read-only working tree and branch inspection.
use super::{
    RepositoryStatus,
    command::{execute_git, git_text},
};
use std::{
    fs,
    path::{Path, PathBuf},
};
/// Resolve a directory inside a working tree to its canonical root.
///
/// # Errors
/// Returns an error for inaccessible paths, bare repositories, invalid UTF-8
/// output or Git failures, including a missing Git executable.
pub fn repository_root(path: &Path) -> crate::Result<PathBuf> {
    Ok(fs::canonicalize(git_text(
        path,
        &["rev-parse", "--show-toplevel"],
    )?)?)
}

/// Inspect the entire worktree, including untracked files and excluding ignored files.
///
/// # Errors
/// Returns an error if Git cannot inspect the directory or its index.
pub fn repository_status(path: &Path) -> crate::Result<RepositoryStatus> {
    let out = execute_git(
        path,
        &[
            "status",
            "--porcelain=v2",
            "-z",
            "--no-renames",
            "--untracked-files=normal",
            "--ignore-submodules=none",
        ],
    )?;
    // Disabling rename records keeps every NUL-delimited entry self-contained.
    Ok(if out.is_empty() {
        RepositoryStatus::Clean
    } else if out.split(|b| *b == 0).any(|line| line.starts_with(b"u ")) {
        RepositoryStatus::Conflicted
    } else {
        RepositoryStatus::Modified
    })
}

/// Return the active branch even before its first commit, or `None` for detached HEAD.
///
/// # Errors
/// Returns an error if Git fails or the branch name is not UTF-8.
pub fn current_branch(path: &Path) -> crate::Result<Option<String>> {
    let branch = git_text(path, &["branch", "--show-current"])?;
    Ok((!branch.is_empty()).then_some(branch))
}

/// Check whether two directories are worktrees of the same repository.
pub(crate) fn same_repository(a: &Path, b: &Path) -> crate::Result<bool> {
    let shared = |path| {
        git_text(
            path,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )
    };
    Ok(fs::canonicalize(shared(a)?)? == fs::canonicalize(shared(b)?)?)
}

/// Return the full HEAD commit ID, or `None` before the first commit.
///
/// # Errors
/// Returns an error if Git cannot read the repository or resolve HEAD.
pub fn head_commit(path: &Path) -> crate::Result<Option<String>> {
    let id = git_text(
        path,
        &[
            "rev-list",
            "--max-count=1",
            "--ignore-missing",
            "HEAD",
            "--",
        ],
    )?;
    Ok((!id.is_empty()).then_some(id))
}

/// List local branch names in refname order, excluding remote refs and tags.
/// An unborn branch has no ref yet and is omitted.
///
/// # Errors
/// Returns an error if Git fails or a branch name is not UTF-8.
pub fn list_branches(path: &Path) -> crate::Result<Vec<String>> {
    let names = git_text(
        path,
        &[
            "for-each-ref",
            "--sort=refname",
            "--format=%(refname:strip=2)",
            "refs/heads/",
        ],
    )?;
    Ok(names.lines().map(str::to_owned).collect())
}
