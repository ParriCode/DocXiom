//! Committed history and tree comparisons.
use super::command::{execute_git, git_failure, git_text, invoke};
use crate::{
    Result,
    error::{DocumentError, GitError},
};

/// Read regular Markdown blobs from a pinned tree, never following symlinks.
pub(crate) fn markdown_blobs(path: &Path, tip: &str) -> Result<Vec<(PathBuf, String)>> {
    let tree = execute_git(path, &["ls-tree", "-rz", "--full-tree", tip])?;
    let mut notes = Vec::new();
    for entry in tree
        .split(|b| *b == 0)
        .filter(|e| e.starts_with(b"100") && e.ends_with(b".md"))
    {
        let entry = std::str::from_utf8(entry).map_err(DocumentError::Path)?;
        let (header, name) = entry
            .split_once('\t')
            .ok_or(GitError::InvalidOutput("invalid Git tree entry"))?;
        let id = header
            .split_whitespace()
            .last()
            .ok_or(GitError::InvalidOutput("missing blob ID"))?;
        let bytes = execute_git(path, &["cat-file", "blob", id])?;
        notes.push((
            PathBuf::from(name),
            String::from_utf8(bytes).map_err(|e| DocumentError::Encoding {
                note: crate::error::note_label(Path::new(name)),
                path: name.into(),
                source: e.utf8_error(),
            })?,
        ));
    }
    Ok(notes)
}

/// Use matching diff options for the path list and patch, including root commits.
pub(crate) fn scan_diff(
    path: &Path,
    tip: &str,
    since: Option<&str>,
) -> Result<(Option<String>, Vec<PathBuf>, Vec<u8>)> {
    let base = if let Some(rev) = since {
        Some(commit_id(path, rev)?)
    } else {
        git_text(path, &["rev-list", "--parents", "-1", tip, "--"])?
            .split_whitespace()
            .nth(1)
            .map(str::to_owned)
    };
    let mut args = vec![
        "diff-tree",
        "--root",
        "--no-commit-id",
        "-r",
        "--no-renames",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--no-relative",
    ];
    if let Some(id) = &base {
        args.push(id);
    }
    args.push(tip);
    let mut names = args.clone();
    names.extend(["--name-only", "-z", "--"]);
    let files = paths(&execute_git(path, &names)?)?;
    args.extend(["--patch", "--unified=0", "--"]);
    let patch = execute_git(path, &args)?;
    Ok((base, files, patch))
}
use std::path::{Path, PathBuf};
/// Resolve one revision before constructing ranges or passing arguments to diff.
pub(crate) fn commit_id(path: &Path, revision: &str) -> Result<String> {
    if revision.is_empty() || revision.starts_with('-') || revision.contains(':') {
        return Err(GitError::InvalidInput("invalid commit revision").into());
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

/// Check whether `b` is `a` or descends from it.
pub(crate) fn ancestor(path: &Path, a: &str, b: &str) -> Result<bool> {
    let out = invoke(path, &["merge-base", "--is-ancestor", a, b])?;
    match out.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(git_failure(path, "merge-base", &out)),
    }
}

/// List full commit IDs reachable from `source` but absent from `integrated`.
///
/// Parents precede children. The caller selects eligible branches and
/// deduplicates IDs shared by multiple sources.
///
/// # Errors
/// Returns an error if either revision cannot resolve to a commit or Git
/// cannot walk the history.
pub fn pending_commits(path: &Path, integrated: &str, source: &str) -> Result<Vec<String>> {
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
fn diff(path: &Path, from: &str, to: &str, options: &[&str]) -> Result<Vec<u8>> {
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
pub fn committed_diff(path: &Path, from: &str, to: &str) -> Result<Vec<u8>> {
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
pub fn changed_files(path: &Path, from: &str, to: &str) -> Result<Vec<PathBuf>> {
    let bytes = diff(path, from, to, &["--name-only", "--no-renames", "-z"])?;
    paths(&bytes)
}

pub(super) fn paths(bytes: &[u8]) -> Result<Vec<PathBuf>> {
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
            std::str::from_utf8(name).map(PathBuf::from).map_err(|e| {
                GitError::Encoding {
                    operation: "diff".into(),
                    source: e,
                }
                .into()
            })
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
pub fn recheck_revisions(path: &Path, revisions: &[(&str, &str)]) -> Result<bool> {
    for &(revision, expected) in revisions {
        if commit_id(path, revision)? != expected {
            return Ok(false);
        }
    }
    Ok(true)
}
