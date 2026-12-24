//! Local Git operations for DocXiom.
mod command;
mod diff;
mod inspect;
mod write;
pub(crate) use diff::{ancestor, commit_id, markdown_blobs, scan_diff};
pub(crate) use inspect::same_repository;
pub(crate) use write::{
    agent_root, ignored_creation, is_integrate_checked_out, merge_into_worktree,
};
pub use write::{commit_changes, create_branch, create_worktree, merge_into_integrate};

/// Outcome of publishing a validated documentation candidate.
#[derive(Debug, PartialEq, Eq)]
pub enum MergeResult {
    /// The integration reference advanced.
    Merged {
        /// Full ID of the new integration tip.
        commit: String,
    },
    /// The candidate is already reachable from the integration branch.
    AlreadyIntegrated,
    /// Git found unresolved paths while computing the merge.
    Conflict {
        /// Paths relative to the repository root.
        files: Vec<std::path::PathBuf>,
    },
    /// The candidate or integration tip moved after validation.
    RevisionChanged,
    /// A divergent history requires a new candidate and a fresh scan.
    NeedsValidation,
}

pub use diff::{changed_files, committed_diff, pending_commits, recheck_revisions};
pub use inspect::{current_branch, head_commit, list_branches, repository_root, repository_status};

/// Summary of the index and working tree, with conflicts taking priority.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepositoryStatus {
    /// No pending changes visible to Git.
    Clean,
    /// Staged, unstaged or untracked changes.
    Modified,
    /// At least one unresolved index entry.
    Conflicted,
}
