//! Conditions that stop an integration.

use super::DocXiomError;
use errxiom::Diagnose;
use thiserror::Error;

/// Reasons to stop before publishing documentation, or after publishing it without saving progress.
#[derive(Debug, Error, Diagnose)]
#[category("INT")]
pub enum IntegrateError {
    /// The dedicated worktree has edits that were never committed.
    #[code(1)]
    #[details("Integration · worktree status")]
    #[reason("The DocXiom worktree contains uncommitted edits, possibly from an interrupted run.")]
    #[solution(
        "Inspect .docxiom/worktree and commit or discard those edits before running integrate again."
    )]
    #[error("agent worktree is not clean")]
    DirtyWorktree,
    /// Pending proposals and newer user commits changed the same lines.
    #[code(2)]
    #[details("Integration · git merge-tree")]
    #[reason(
        "Your latest notes conflict with proposals waiting in the integrate branch. No agent was started."
    )]
    #[solution("Merge integrate into your branch, resolve the conflicts and run integrate again.")]
    #[error("user notes conflict with pending proposals")]
    Conflict,
    /// Progress is stored per branch, so a source needs one.
    #[code(3)]
    #[details("Integration · source branch")]
    #[reason(
        "A source repository is not on a branch, so its progress cannot be saved. No agent was started."
    )]
    #[solution("Switch the source repository to a branch and run integrate again.")]
    #[error("source has a detached HEAD")]
    DetachedSource,
    /// Moving a checked-out branch would leave its working tree out of date.
    #[code(4)]
    #[details("Integration · git worktree list")]
    #[reason("The integrate branch is open in a working tree and cannot be updated.")]
    #[solution("Switch that working tree to another branch and run integrate again.")]
    #[error("integrate is checked out")]
    CheckedOut,
    /// Another process moved a branch after the checks.
    #[code(5)]
    #[details("Integration · reference update")]
    #[reason(
        "The integrate branch changed during the run. The edits are committed in docs-update but were not published."
    )]
    #[solution("Run integrate again to include both changes.")]
    #[error("integration branch moved")]
    Moved,
    /// The worktree was created for a different knowledge base.
    #[code(6)]
    #[details("Integration · worktree ownership")]
    #[reason("The DocXiom worktree belongs to another knowledge base.")]
    #[solution(
        "Remove .docxiom/worktree with git worktree remove from the previous knowledge base, then run integrate again."
    )]
    #[error("worktree belongs to another repository")]
    ForeignWorktree,
    /// Documentation was published, but the next run will analyze the same commits.
    #[code(7)]
    #[details("Integration · State::advance")]
    #[reason("The documentation was integrated, but the progress could not be saved.")]
    #[solution(
        "Check the state file and its directory. Running integrate again is safe but repeats the analysis."
    )]
    #[error("integrated without saving progress")]
    Progress(#[source] Box<DocXiomError>),
    /// Another process holds the integration lock.
    #[code(8)]
    #[details("Integration · File::try_lock")]
    #[reason("Another integration is already running.")]
    #[solution("Wait for it to finish and run integrate again.")]
    #[error("integration already running")]
    Busy,
}
