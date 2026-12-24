//! Git process and precondition failures.

use errxiom::Diagnose;
use std::{borrow::Cow, process::ExitStatus, str::Utf8Error};
use thiserror::Error;

/// Safe categories inferred at the Git process boundary. Raw stderr stays private.
#[derive(Debug, Error, Clone, Copy, Diagnose)]
pub enum GitDetail {
    /// Git reported insufficient permissions. This does not identify which file was denied.
    #[error("permission denied")]
    #[reason("Access to the repository was denied.")]
    #[solution("Check read permissions for the project and its metadata.")]
    Permission,
    /// Git could not discover a repository from the selected directory.
    #[error("not a Git repository")]
    #[reason("The directory is not part of a version-controlled project.")]
    #[solution("Choose a directory inside an existing Git repository.")]
    NotRepository,
    /// Git reported that another worktree is using the requested branch.
    #[error("branch already checked out")]
    #[reason("Another worktree is using the selected branch.")]
    #[solution("Check which worktree owns the branch before continuing.")]
    CheckedOut,
    /// Git could not resolve the requested revision to a single object.
    #[error("revision could not be resolved")]
    #[reason("The requested revision could not be found.")]
    #[solution("Check the revision in each source or omit --since.")]
    Revision,
    /// The process failed without a nonblank diagnostic.
    #[error("no diagnostic from Git")]
    Empty,
    /// The diagnostic could not be decoded as UTF-8. The exit status is still available.
    #[error("non-UTF-8 Git diagnostic")]
    Encoding,
    /// No recognized condition matched. Avoid inferring a specific recovery action.
    #[error("check repository state and permissions")]
    Other,
}

/// Git process failures and local preconditions.
#[derive(Debug, Error, Diagnose)]
#[category("GIT")]
pub enum GitError {
    /// Git started and returned an unexpected status. Check state before retrying a write.
    #[code(1)]
    #[details("Git · git::command::invoke · {operation} · {status}")]
    #[reason("{reason}")]
    #[solution("{solution}")]
    #[error("git {operation} failed in {repository:?} ({status}): {detail}")]
    Command {
        /// Public explanation selected from the classified Git response.
        reason: Cow<'static, str>,
        /// Safe next step for this failure category.
        solution: Cow<'static, str>,
        /// Git subcommand without its arguments.
        operation: String,
        /// Local repository label, omitted from public diagnostics.
        repository: std::ffi::OsString,
        /// Process exit code or signal, even when stderr was empty.
        status: ExitStatus,
        /// Sanitized classification used to refine the recovery advice.
        detail: GitDetail,
    },
    /// Git output expected to be text contained invalid UTF-8.
    #[code(2)]
    #[details("Git · {source}")]
    #[reason("The repository returned text that is not valid UTF-8.")]
    #[solution("Check the encoding of file and branch names.")]
    #[error("git {operation} returned invalid UTF-8 at byte {}", source.valid_up_to())]
    Encoding {
        /// Git operation whose text output could not be decoded.
        operation: String,
        /// Byte position and length information without the original bytes.
        #[source]
        source: Utf8Error,
    },
    /// An argument or local precondition prevented the requested operation.
    #[code(3)]
    #[details("Git · input validation")]
    #[reason("The requested repository operation has invalid input.")]
    #[solution("Check the paths and revision names.")]
    #[error("{0}")]
    InvalidInput(&'static str),
    /// Decoded Git output violated the expected structure or consistency checks.
    #[code(4)]
    #[details("Git · output validation")]
    #[reason("The repository returned unexpected data.")]
    #[solution("Verify the repository is readable and check the installed Git version.")]
    #[error("{0}")]
    InvalidOutput(&'static str),
    /// The named local branch already exists. Its starting revision may differ.
    #[code(5)]
    #[details("Git · branch creation")]
    #[reason("The branch already exists.")]
    #[solution("Check existing branches before choosing another name.")]
    #[error("branch '{0}' already exists")]
    BranchExists(String),
    /// The requested worktree location is occupied. Choose a fresh destination.
    #[code(6)]
    #[details("Git · worktree creation")]
    #[reason("The worktree destination already exists.")]
    #[solution("Choose an unused directory outside the checkout.")]
    #[error("worktree destination already exists")]
    DestinationExists,
    /// The local branch required for the worktree could not be found.
    #[code(7)]
    #[details("Git · branch lookup")]
    #[reason("The selected branch does not exist.")]
    #[solution("Select an existing local branch.")]
    #[error("worktree branch does not exist (git show-ref exited with status 1)")]
    MissingBranch,
    /// The checkout exists, but DocXiom could not record its ownership.
    #[code(8)]
    #[details("Git · register_worktree")]
    #[reason("The working tree was created, but DocXiom could not finish preparing it.")]
    #[solution(
        "Check it with git worktree list and remove it with git worktree remove before retrying."
    )]
    #[error("worktree created but registration failed")]
    Unregistered(#[source] Box<super::DocXiomError>),
}
