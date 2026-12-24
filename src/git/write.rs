//! Explicit writes to local branches and dedicated documentation worktrees.

use super::{
    MergeResult, RepositoryStatus,
    command::{execute_git, git_failure, git_text, invoke},
    current_branch,
    diff::{ancestor, commit_id, paths},
    repository_root, repository_status,
};
use crate::error::with_secondary;
use crate::{
    Result,
    error::{DocXiomError, GitError},
};
use std::{
    fs, io,
    path::{Component, Path, PathBuf},
};

const TARGET: &str = "refs/heads/integrate";

fn invalid(message: &'static str) -> DocXiomError {
    GitError::InvalidInput(message).into()
}
fn branch_ref(name: &str) -> Result<String> {
    if name.starts_with('-') || name == "HEAD" {
        return Err(invalid("invalid local branch name"));
    }
    Ok(format!("refs/heads/{name}"))
}

/// Create a local branch at a resolved commit without switching branches.
/// Returns its starting commit ID.
///
/// # Errors
/// Invalid names, unresolved bases and Git failures are errors. An existing
/// branch returns [`io::ErrorKind::AlreadyExists`] and is never reset.
pub fn create_branch(repository: &Path, branch: &str, base: &str) -> Result<String> {
    let reference = branch_ref(branch)?;
    execute_git(repository, &["check-ref-format", &reference])?;
    if super::list_branches(repository)?
        .iter()
        .any(|b| b == branch)
    {
        return Err(GitError::BranchExists(branch.into()).into());
    }
    let id = commit_id(repository, base)?;
    execute_git(repository, &["branch", "--no-track", branch, &id])?;
    Ok(id)
}

fn marker(root: &Path) -> Result<PathBuf> {
    Ok(PathBuf::from(git_text(root, &["rev-parse", "--absolute-git-dir"])?).join("docxiom-agent"))
}

/// Check out an existing local branch in a new linked worktree.
/// Relative destinations resolve from the process working directory.
/// Returns the canonical root. The private Git directory records the assigned branch.
///
/// # Errors
/// Rejects existing destinations, missing or busy branches and failed checkouts.
/// A missing local branch returns [`io::ErrorKind::NotFound`]. If registration
/// fails after checkout, the worktree remains for inspection. Check the
/// destination and `git worktree list` before retrying.
pub fn create_worktree(repository: &Path, destination: &Path, branch: &str) -> Result<PathBuf> {
    let reference = branch_ref(branch)?;
    execute_git(repository, &["check-ref-format", &reference])?;
    let out = invoke(repository, &["show-ref", "--verify", "--quiet", &reference])?;
    match out.status.code() {
        Some(0) => {}
        Some(1) => {
            return Err(GitError::MissingBranch.into());
        }
        _ => return Err(git_failure(repository, "show-ref", &out)),
    }
    let dest = std::path::absolute(destination)?;
    if dest.try_exists()? {
        return Err(GitError::DestinationExists.into());
    }
    let name = dest
        .to_str()
        .ok_or_else(|| invalid("worktree path must be UTF-8"))?;
    execute_git(
        repository,
        &["worktree", "add", "--no-guess-remote", "--", name, branch],
    )?;
    register_worktree(&dest, branch).map_err(|e| GitError::Unregistered(Box::new(e)).into())
}

fn register_worktree(dest: &Path, branch: &str) -> Result<PathBuf> {
    let root = dest.canonicalize()?;
    if current_branch(&root)?.as_deref() != Some(branch) {
        return Err(invalid("unexpected worktree branch"));
    }
    let marker = marker(&root)?;
    fs::write(marker, branch)?;
    Ok(root)
}

/// Resolve a linked worktree created by DocXiom and still on its assigned branch.
pub(crate) fn agent_root(path: &Path) -> Result<PathBuf> {
    let root = repository_root(path)?;
    if root != path.canonicalize()? || !root.join(".git").symlink_metadata()?.is_file() {
        return Err(invalid("expected a linked agent worktree root"));
    }
    let branch =
        current_branch(&root)?.ok_or_else(|| invalid("agent worktree has detached HEAD"))?;
    if !(branch == "docs-update" || branch.starts_with("fix/"))
        || fs::read_to_string(marker(&root)?)? != branch
    {
        return Err(invalid(
            "expected a DocXiom worktree on its assigned docs-update or fix branch",
        ));
    }
    Ok(root)
}

/// Accept individual relative files, including tracked deletions. A deleted
/// directory must never expand a pathspec to all its former descendants.
fn file_name<'a>(root: &Path, file: &'a Path, staged: &[PathBuf]) -> Result<Option<&'a str>> {
    let name = file
        .to_str()
        .ok_or_else(|| invalid("file path must be UTF-8"))?;
    if name.is_empty()
        || file
            .components()
            .any(|c| !matches!(c,Component::Normal(s) if s != ".git"))
    {
        return Err(invalid(
            "expected a relative file inside the agent worktree",
        ));
    }
    let full = root.join(file);
    match full.symlink_metadata() {
        Ok(meta) if meta.is_file() && full.canonicalize()?.starts_with(root) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let tracked = execute_git(root, &["ls-files", "-z", "--", name])?;
            if tracked.is_empty() && staged.contains(&file.to_owned()) {
                return Ok(None);
            }
            if paths(&tracked)? != [file] {
                return Err(invalid("expected a tracked file deletion"));
            }
        }
        Err(e) => return Err(e.into()),
        Ok(_) => {
            return Err(invalid(
                "directories, symlinks and external paths are not allowed",
            ));
        }
    }
    Ok(Some(name))
}

fn staged_paths(root: &Path) -> Result<Vec<PathBuf>> {
    paths(&execute_git(
        root,
        &[
            "diff",
            "--cached",
            "--name-only",
            "--no-renames",
            "-z",
            "--",
        ],
    )?)
}

/// Commit only the listed relative paths in a DocXiom agent worktree.
/// Returns the full commit ID or `None` if no selected content changed.
/// Uses a process-local DocXiom identity and literal pathspecs.
///
/// # Errors
/// Rejects invalid files, conflicts, unrelated staged edits and blank messages.
/// Only a missing path is considered for deletion. Other metadata errors
/// propagate before staging. If Git fails after staging, selected edits may
/// remain staged for review.
pub fn commit_changes(worktree: &Path, files: &[PathBuf], message: &str) -> Result<Option<String>> {
    let root = agent_root(worktree)?;
    if message.trim().is_empty() {
        return Err(invalid("commit message is empty"));
    }
    if files.is_empty() {
        return Ok(None);
    }
    if repository_status(&root)? == RepositoryStatus::Conflicted {
        return Err(invalid("resolve conflicts before committing"));
    }
    let staged = staged_paths(&root)?;
    if staged.iter().any(|p| !files.contains(p)) {
        return Err(invalid("unrelated staged changes in agent worktree"));
    }
    let mut add = vec!["add", "--"];
    for file in files {
        if let Some(name) = file_name(&root, file, &staged)? {
            add.push(name);
        }
    }
    if add.len() > 2 {
        execute_git(&root, &add)?;
    }
    let selected = staged_paths(&root)?;
    if selected.is_empty() {
        return Ok(None);
    }
    if selected.iter().any(|p| !files.contains(p)) {
        return Err(invalid("unexpected staged paths"));
    }
    let mut commit = vec!["commit", "--only", "-m", message, "--"];
    for file in &selected {
        commit.push(
            file.to_str()
                .ok_or_else(|| invalid("file path must be UTF-8"))?,
        );
    }
    execute_git(&root, &commit)?;
    commit_id(&root, "HEAD").map(Some)
}

/// Compute a merge without changing files. Returns conflicting paths, or `None` if it is clean.
fn merge_conflicts(root: &Path, ours: &str, theirs: &str) -> Result<Option<Vec<PathBuf>>> {
    let out = invoke(
        root,
        &[
            "merge-tree",
            "--write-tree",
            "--name-only",
            "--no-messages",
            "-z",
            ours,
            theirs,
        ],
    )?;
    match out.status.code() {
        Some(0) => Ok(None),
        Some(1) => {
            let mut entries = out.stdout.splitn(2, |b| *b == 0);
            entries.next();
            let files = entries
                .next()
                .ok_or_else(|| invalid("missing conflict paths"))?;
            Ok(Some(paths(files)?))
        }
        _ => Err(git_failure(root, "merge-tree", &out)),
    }
}

/// Merge a commit into the branch of a clean agent worktree.
/// Returns false without changing anything when the merge would conflict.
pub(crate) fn merge_into_worktree(worktree: &Path, commit: &str) -> Result<bool> {
    let root = agent_root(worktree)?;
    if repository_status(&root)? != RepositoryStatus::Clean {
        return Err(invalid("agent worktree must be clean"));
    }
    let id = commit_id(&root, commit)?;
    if ancestor(&root, &id, "HEAD")? {
        return Ok(true);
    }
    if !ancestor(&root, "HEAD", &id)? && merge_conflicts(&root, "HEAD", &id)?.is_some() {
        return Ok(false);
    }
    // Explicit options override merge settings in the user's Git configuration.
    let message = "docs: combine notes with pending updates";
    execute_git(
        &root,
        &[
            "merge",
            "--ff",
            "--commit",
            "--no-squash",
            "-q",
            "-m",
            message,
            &id,
        ],
    )?;
    Ok(true)
}

/// Check every worktree of the repository, since moving a checked-out branch is unsafe.
pub(crate) fn is_integrate_checked_out(path: &Path) -> Result<bool> {
    let worktrees = execute_git(path, &["worktree", "list", "--porcelain", "-z"])?;
    Ok(worktrees
        .split(|b| *b == 0)
        .any(|line| line == b"branch refs/heads/integrate"))
}

/// Publish a validated candidate by fast-forwarding `integrate` with an
/// expected-old-ID guard. Supply full IDs for the agent HEAD and integration
/// tip captured during validation. No checkout or user index is changed.
/// Divergent histories are inspected with Git merge-tree and left for review.
///
/// # Errors
/// Returns an error for an unauthorized or dirty worktree, missing refs,
/// a checked-out integration branch, or a failed Git operation.
pub fn merge_into_integrate(
    worktree: &Path,
    source_commit: &str,
    expected_integrate_commit: &str,
) -> Result<MergeResult> {
    let root = agent_root(worktree)?;
    if repository_status(&root)? != RepositoryStatus::Clean {
        return Err(invalid("agent worktree must be clean"));
    }
    let tip = commit_id(&root, TARGET)?;
    let candidate = commit_id(&root, "HEAD")?;
    if tip != expected_integrate_commit || candidate != source_commit {
        return Ok(MergeResult::RevisionChanged);
    }
    if ancestor(&root, &candidate, &tip)? {
        return Ok(MergeResult::AlreadyIntegrated);
    }
    if !ancestor(&root, &tip, &candidate)? {
        return Ok(match merge_conflicts(&root, &tip, &candidate)? {
            None => MergeResult::NeedsValidation,
            Some(files) => MergeResult::Conflict { files },
        });
    }
    if is_integrate_checked_out(&root)? {
        return Err(invalid("integrate is checked out in another worktree"));
    }
    if let Err(e) = execute_git(
        &root,
        &["update-ref", "--no-deref", TARGET, &candidate, &tip],
    ) {
        return match commit_id(&root, TARGET) {
            Ok(current) if current != tip => Ok(MergeResult::RevisionChanged),
            Ok(_) => Err(e),
            Err(check) => Err(with_secondary(e, "could not recheck integrate", check)),
        };
    }
    Ok(MergeResult::Merged { commit: candidate })
}

/// Check a proposed creation before writing anything into an ignored directory.
pub(crate) fn ignored_creation(root: &Path, path: &Path) -> Result<bool> {
    let name = path
        .to_str()
        .ok_or_else(|| invalid("file path must be UTF-8"))?;
    // check-ignore rejects Git's literal pathspec magic. Prefix the relative path
    // so it cannot start with pathspec magic or a command option.
    let out = invoke(
        root,
        &[
            "--no-literal-pathspecs",
            "check-ignore",
            "-q",
            "--",
            &format!("./{name}"),
        ],
    )?;
    match out.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(git_failure(root, "check-ignore", &out)),
    }
}
