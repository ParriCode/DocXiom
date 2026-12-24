//! Typed failures with ErrXiom guidance. Technical Display output, parser sources
//! and subprocess buffers can contain private data and must stay out of logs.
//!
//! Match [`DocXiomError::primary`] to choose a recovery action. Call
//! [`Diagnose::diagnose`] on the outer error to retain source labels and
//! cleanup failures. The CLI supplies the action and selects detail visibility.
//!
//! Each domain has its own file and code category. This module joins them.

mod agent;
mod analysis;
mod cli;
mod config;
mod context;
mod edit;
mod git;
mod integrate;
mod state;

pub use agent::{AgentError, AgentFailure};
pub use analysis::{AnalysisError, DocumentError};
pub use cli::CliError;
pub use config::ConfigError;
pub use context::{ErrorContext, Operation, with_secondary};
pub use edit::EditError;
pub use git::{GitDetail, GitError};
pub use integrate::IntegrateError;
pub use state::StateError;

use errxiom::Diagnose;
use std::io::{self, ErrorKind};
use thiserror::Error;

/// Result of a library operation.
pub type Result<T> = std::result::Result<T, DocXiomError>;

/// Use [`Diagnose::diagnose`] to obtain safe guidance without consuming the error.
///
/// ```
/// use docxiom::{error::AgentError, DocXiomError};
/// use errxiom::Diagnose;
/// let error = DocXiomError::from(AgentError::Timeout(30));
/// let report = error.diagnose().failure("Could not review the scan");
/// assert_eq!(report.code.to_string(), "AGENT-002");
/// ```
///
/// Match [`Self::primary`] to decide how to recover, retaining the outer error for reporting.
#[derive(Debug, Error, Diagnose)]
#[error("{0}")]
#[diagnose(transparent)]
#[category("CLI")]
pub enum DocXiomError {
    /// An unclassified OS failure. Never interpolate arbitrary OS error text.
    #[code(4)]
    #[details("I/O")]
    #[reason("A file or stream could not be accessed.")]
    #[solution("Check file access and available storage.")]
    Io(#[from] io::Error),
    /// The settings could not be loaded, validated or persisted.
    Config(#[from] ConfigError),
    /// Saved progress is invalid or no longer matches the source history.
    State(#[from] StateError),
    /// A repository precondition or Git subprocess failed.
    Git(#[from] GitError),
    /// An agent setting, process or response failed validation.
    Agent(#[from] AgentError),
    /// An integration stopped before or just after publishing.
    Integrate(#[from] IntegrateError),
    /// The agent's edits failed a check and were discarded.
    Edit(#[from] EditError),
    /// A committed Markdown path, body or header could not be decoded.
    Document(#[from] DocumentError),
    /// The scan could not collect evidence or encode the report.
    Analysis(#[from] AnalysisError),
    /// Additional facts about the operation, kept until the caller requests a diagnosis.
    Context(#[from] ErrorContext),
}

impl DocXiomError {
    /// Return the original I/O category or its domain equivalent.
    /// A secondary failure never changes this category.
    pub fn kind(&self) -> ErrorKind {
        use ErrorKind::*;
        match self.primary() {
            Self::Io(e) => e.kind(),
            Self::Config(ConfigError::DuplicateRepository)
            | Self::Git(GitError::BranchExists(_) | GitError::DestinationExists) => AlreadyExists,
            Self::Git(GitError::MissingBranch) => NotFound,
            Self::Git(GitError::InvalidInput(_))
            | Self::Config(ConfigError::InvalidOption(_) | ConfigError::StatePath(_))
            | Self::Agent(AgentError::MissingScript | AgentError::ExpectedFile) => InvalidInput,
            Self::Agent(AgentError::Unsupported) => Unsupported,
            Self::Agent(AgentError::Timeout(_)) => TimedOut,
            Self::Agent(AgentError::NotExecutable) => PermissionDenied,
            Self::Agent(AgentError::Workspace) => NotADirectory,
            Self::Git(GitError::Command { .. })
            | Self::Agent(AgentError::Failed { .. })
            | Self::Config(ConfigError::Serialize(_))
            | Self::State(StateError::Serialize(_))
            | Self::Analysis(
                AnalysisError::MissingKnowledgeBase
                | AnalysisError::MissingSources
                | AnalysisError::NoCommits
                | AnalysisError::Toon(_),
            ) => Other,
            _ => InvalidData,
        }
    }
}

/// Only expose a validated basename in a document diagnosis.
pub(crate) fn note_label(path: &std::path::Path) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .and_then(label)
        .map(|name| format!(" ({name})"))
        .unwrap_or_default()
}

// Only short display names may identify a source or note.
pub(crate) fn label(name: &str) -> Option<&str> {
    (!name.is_empty()
        && name.len() <= 80
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || " ._-".contains(c)))
    .then_some(name)
}

/// Include only the OS category and code, since system text can expose inputs.
pub(super) fn os_details(stage: &str, err: &io::Error) -> String {
    let mut text = format!("{stage} · {:?}", err.kind());
    if let Some(code) = err.raw_os_error() {
        text.push_str(&format!(" · OS code {code}"));
    }
    text
}
