//! Committed history and tree comparisons.
use super::command::{execute_git, git_text};
use std::{
    io,
    path::{Path, PathBuf},
};
/// Resolve one revision before constructing ranges or passing arguments to diff.
pub(super) fn commit_id(path: &Path, revision: &str) -> io::Result<String> {
    if revision.is_empty() || revision.starts_with('-') || revision.contains(':') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid commit revision '{revision}'"),
        ));
    }
    git_text(
        path,
        &[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{revision}^{{commit}}"),
        ],
    )
}

/// List full commit IDs reachable from `source` but absent from `integrated`.
///
/// Parents precede children. The caller selects eligible branches and
/// deduplicates IDs shared by multiple sources.
///
/// # Errors
/// Returns an error if either revision cannot resolve to a commit or Git
/// cannot walk the history.
pub fn pending_commits(path: &Path, integrated: &str, source: &str) -> io::Result<Vec<String>> {
    let base = commit_id(path, integrated)?;
    let tip = commit_id(path, source)?;
    let ids = git_text(
        path,
        &[
            "rev-list",
            "--reverse",
            "--topo-order",
            &format!("{base}..{tip}"),
            "--",
        ],
    )?;
    Ok(ids.lines().map(str::to_owned).collect())
}

/// Compare two committed trees without consulting staged or unstaged content.
fn diff(path: &Path, from: &str, to: &str, options: &[&str]) -> io::Result<Vec<u8>> {
    let base = commit_id(path, from)?;
    let tip = commit_id(path, to)?;
    let mut args = vec![
        "diff",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--no-relative",
        "--ignore-submodules=none",
    ];
    args.extend_from_slice(options);
    args.extend([base.as_str(), tip.as_str(), "--"]);
    execute_git(path, &args)
}

/// Return Git patch bytes from `from` to `to`, preserving non-UTF-8 content.
///
/// Both arguments accept commit IDs or revision names. Use pinned IDs to
/// compare the same snapshots across calls. Equal trees yield an empty patch.
///
/// # Errors
/// Returns an error for invalid revisions or a failed Git comparison.
pub fn committed_diff(path: &Path, from: &str, to: &str) -> io::Result<Vec<u8>> {
    diff(path, from, to, &["--patch", "--find-renames"])
}

/// Return repository-relative changed paths in Git order.
///
/// Renames contribute both the deleted and added paths. NUL separation
/// preserves whitespace, including embedded newlines.
///
/// # Errors
/// Returns an error if the revisions or comparison fail, or a filename
/// cannot be represented on this platform.
pub fn changed_files(path: &Path, from: &str, to: &str) -> io::Result<Vec<PathBuf>> {
    let bytes = diff(path, from, to, &["--name-only", "--no-renames", "-z"])?;
    paths(&bytes)
}

pub(super) fn paths(bytes: &[u8]) -> io::Result<Vec<PathBuf>> {
    bytes
        .split(|b| *b == 0)
        .filter(|name| !name.is_empty())
        .map(|name| {
            #[cfg(unix)]
            {
                use std::os::unix::ffi::OsStrExt;
                Ok(PathBuf::from(std::ffi::OsStr::from_bytes(name)))
            }
            #[cfg(not(unix))]
            std::str::from_utf8(name)
                .map(PathBuf::from)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
        })
        .collect()
}

/// Compare each live revision name with its expected full commit ID.
///
/// Returns false on the first mismatch, including commits with identical
/// trees. This sequential check does not lock refs against later updates.
///
/// # Errors
/// Returns an error if a checked revision is missing or Git cannot resolve it.
pub fn recheck_revisions(path: &Path, revisions: &[(&str, &str)]) -> io::Result<bool> {
    for &(revision, expected) in revisions {
        if commit_id(path, revision)? != expected {
            return Ok(false);
        }
    }
    Ok(true)
}
