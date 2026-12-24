//! Publish checked documentation edits on the `integrate` branch.
//!
//! The steps are ordered so that a failure never loses work: prepare, propose,
//! commit, publish and finally save progress. The user's branch, index and
//! files are never touched.

use super::edit::{NoteAction, Proposal, propose_edits};
use crate::{
    Result,
    analysis::{self, AnalysisReport, ScanReport},
    config::DocxiomConfig,
    error::{EditError, GitError, IntegrateError, Operation, label},
    git::{self, MergeResult, RepositoryStatus},
    state::{Progress, State},
};
use std::{
    fs::{self, File, TryLockError},
    path::{Path, PathBuf},
};

/// Branch owned by DocXiom and checked out in its worktree.
const WORK_BRANCH: &str = "docs-update";
const INTEGRATE: &str = "integrate";

/// Outcome of one completed integration.
pub struct Integration {
    /// Decisions, analyzed revisions and cost.
    pub proposal: Proposal,
    /// Commit with the new documentation, or `None` when no note changed.
    pub commit: Option<String>,
}

/// Analyze pending source commits, update their notes and save progress.
///
/// The first run creates the `integrate` and `docs-update` branches and a
/// worktree beside the configuration. Notes are read from that worktree, which
/// combines the user's current commit with proposals that are still unmerged.
/// The agent does not start without pending source changes.
///
/// # Errors
/// Returns [`IntegrateError`] when a precondition fails or a branch moves.
/// Before publishing, `integrate` and the progress keep their values. Only
/// [`IntegrateError::Progress`] reports a failure after publishing.
pub fn integrate(config: &DocxiomConfig) -> Result<Integration> {
    config.agent_settings()?;
    let vault = git::repository_root(analysis::required_vault(config)?)?;
    for source in &config.git_repositories {
        if git::current_branch(&source.path)?.is_none() {
            return Err(IntegrateError::DetachedSource.into());
        }
    }
    let _lock = lock(&config.lock_path())?;
    let worktree = prepare(&vault, &config.worktree_path())?;
    let published = git::commit_id(&vault, INTEGRATE)?;

    let mut candidate = config.clone();
    candidate.git_knowledge_database = Some(worktree.clone());
    let proposal = propose_edits(&candidate, None)?;

    let completed = progress(&proposal.report)?;
    // New commits can wait for the next run, but rewritten ones invalidate the edits.
    for entry in &completed {
        entry.check_branch()?;
    }
    let commit = commit(&worktree, &proposal)?;
    let tip = git::commit_id(&worktree, "HEAD")?;
    match git::merge_into_integrate(&worktree, &tip, &published)? {
        MergeResult::Merged { .. } | MergeResult::AlreadyIntegrated => {}
        _ => return Err(IntegrateError::Moved.into()),
    }
    State::advance(&config.state_path(), &completed)
        .map_err(|e| IntegrateError::Progress(Box::new(e)))?;
    Ok(Integration { proposal, commit })
}

/// Hold an exclusive lock until the file is dropped, even after a crash.
fn lock(path: &Path) -> Result<File> {
    let failed = |e| Operation::Integration.failed(e);
    let file = File::create(path).map_err(failed)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(IntegrateError::Busy.into()),
        Err(TryLockError::Error(e)) => Err(failed(e)),
    }
}

/// Bring the DocXiom worktree up to date with `integrate` and the user's commit.
fn prepare(vault: &Path, destination: &Path) -> Result<PathBuf> {
    let user = git::head_commit(vault)?.ok_or(crate::error::AnalysisError::NoCommits)?;
    if git::is_integrate_checked_out(vault)? {
        return Err(IntegrateError::CheckedOut.into());
    }
    let branches = git::list_branches(vault)?;
    for (branch, base) in [(INTEGRATE, user.as_str()), (WORK_BRANCH, INTEGRATE)] {
        if !branches.iter().any(|b| b == branch) {
            git::create_branch(vault, branch, base)?;
        }
    }
    let exists = destination
        .try_exists()
        .map_err(|e| Operation::Integration.failed(e))?;
    let worktree = if exists {
        let root = git::agent_root(destination)?;
        if !git::same_repository(vault, &root)? {
            return Err(IntegrateError::ForeignWorktree.into());
        }
        root
    } else {
        git::create_worktree(vault, destination, WORK_BRANCH)?
    };
    if git::repository_status(&worktree)? != RepositoryStatus::Clean {
        return Err(IntegrateError::DirtyWorktree.into());
    }
    for commit in [git::commit_id(vault, INTEGRATE)?, user] {
        if !git::merge_into_worktree(&worktree, &commit)? {
            return Err(IntegrateError::Conflict.into());
        }
    }
    Ok(worktree)
}

/// Describe the analyzed tips in the format used by the state file.
fn progress(report: &ScanReport) -> Result<Vec<Progress>> {
    report
        .sources
        .iter()
        .map(|source| {
            let branch = source.branch.clone();
            Ok(Progress {
                repository: source.root.clone(),
                branch: branch.ok_or(IntegrateError::DetachedSource)?,
                last_processed_commit: source.tip.clone(),
            })
        })
        .collect()
}

/// Write the accepted notes and commit exactly those files.
fn commit(worktree: &Path, proposal: &Proposal) -> Result<Option<String>> {
    // Edits replace complete files, so they must start from the analyzed text.
    if git::commit_id(worktree, "HEAD")? != proposal.report.knowledge_commit
        || git::repository_status(worktree)? != RepositoryStatus::Clean
    {
        return Err(GitError::InvalidInput("agent worktree changed during the run").into());
    }
    let mut files = Vec::new();
    let changed = proposal
        .decisions
        .iter()
        .filter(|d| d.action != NoteAction::Keep);
    // Inspect every destination before the first write, including ignored files and links.
    for d in changed.clone() {
        let mut full = worktree.to_owned();
        for part in d.note.components() {
            full.push(part);
            let leaf = full == worktree.join(&d.note);
            match full.symlink_metadata() {
                Ok(m) if !leaf && m.is_dir() => (),
                Ok(m) if leaf && m.is_file() && d.action != NoteAction::Create => (),
                Err(e)
                    if e.kind() == std::io::ErrorKind::NotFound
                        && d.action == NoteAction::Create =>
                {
                    ()
                }
                Err(e) => return Err(Operation::Integration.failed(e)),
                _ => return Err(EditError::Path.into()),
            }
        }
        if d.action == NoteAction::Create && git::ignored_creation(worktree, &d.note)? {
            return Err(EditError::Path.into());
        }
    }
    for d in changed {
        let full = worktree.join(&d.note);
        let write = || -> std::io::Result<()> {
            use std::io::Write;
            match (&d.action, &d.text) {
                (NoteAction::Create, Some(text)) => {
                    if let Some(parent) = full.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    File::create_new(&full)?.write_all(text.as_bytes())
                }
                (NoteAction::Update, Some(text)) => fs::write(&full, text),
                (NoteAction::Delete, None) => fs::remove_file(&full),
                _ => unreachable!("validated decisions pair writes with text"),
            }
        };
        write().map_err(|e| Operation::Integration.failed(e))?;
        files.push(d.note.clone());
    }
    git::commit_changes(worktree, &files, &message(proposal))
}

/// Trace every edit to its source commits and the agent's reason.
fn message(proposal: &Proposal) -> String {
    let mut lines = vec![
        "docs: update notes after source changes".to_owned(),
        String::new(),
    ];
    for AnalysisReport {
        repository,
        base,
        tip,
        files,
        ..
    } in &proposal.report.sources
    {
        if !files.is_empty() {
            let name = label(repository).unwrap_or("source");
            let base = base.as_deref().unwrap_or("start");
            lines.push(format!("Source: {name} {base:.10}..{tip:.10}"));
        }
    }
    lines.push(String::new());
    for decision in proposal
        .decisions
        .iter()
        .filter(|d| d.action != NoteAction::Keep)
    {
        let operation = match decision.action {
            NoteAction::Create => "create ",
            NoteAction::Delete => "delete (review) ",
            _ => "",
        };
        let text = format!(
            "- {operation}{}: {}",
            decision.note.display(),
            decision.reason
        );
        // Agent text is untrusted: keep one bounded line without control characters.
        let line = text.chars().map(|c| if c.is_control() { ' ' } else { c });
        lines.push(line.take(300).collect());
    }
    lines.join("\n")
}
