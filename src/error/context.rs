//! Facts added while an error travels through the library.

use super::{DocXiomError, label, os_details};
use errxiom::{Diagnose, Diagnosis};
use std::{
    io::{self, ErrorKind},
    path::PathBuf,
};
use thiserror::Error;

/// Facts that change the guidance of another error.
///
/// The advice is assembled from the cause, so read it only through
/// [`Diagnose::diagnose`]. Inspect [`DocXiomError::primary`] and
/// [`DocXiomError::cleanup`] before retrying.
#[derive(Debug, Error)]
pub enum ErrorContext {
    /// Validated public name of the repository that failed.
    #[error("{0}: {1}")]
    Scope(String, #[source] Box<DocXiomError>),
    /// What the OS was asked to do.
    #[error("{0}: {1}")]
    Operation(Operation, #[source] Box<DocXiomError>),
    /// Original failure, private stage label and the failure that followed.
    #[error("{0}. {1}: {2}")]
    Secondary(#[source] Box<DocXiomError>, &'static str, Box<DocXiomError>),
}

impl Diagnose for ErrorContext {
    fn diagnose(&self) -> Diagnosis {
        match self {
            Self::Operation(op, e) => op.guidance(e),
            Self::Scope(scope, e) => {
                let mut report = e.diagnose();
                report.reason = report.reason.map(|r| format!("{scope}: {r}").into());
                report
            }
            Self::Secondary(e, _, cleanup) => {
                let report = e.diagnose();
                let reason = report.reason.as_deref().unwrap_or("The operation failed.");
                let reason = format!(
                    "{reason} Cleanup or verification also failed. The remaining state is uncertain."
                );
                let details = format!(
                    "{} · Secondary failure: {:?}",
                    report.detail_text().unwrap_or_default(),
                    cleanup.kind()
                );
                report
                    .reason(reason)
                    .details(details)
                    .solution("Inspect the affected files and temporary workspace before retrying.")
            }
        }
    }
}

/// Operations whose recovery depends on what the OS was asked to do.
#[derive(Debug, Error, Diagnose)]
#[category("IO")]
pub enum Operation {
    /// Resolving or validating the supplied directory failed before Git started.
    #[code(1)]
    #[details("Filesystem · std::fs::canonicalize")]
    #[error("cannot resolve repository path {0:?}")]
    #[reason("The repository directory could not be accessed.")]
    #[solution("Check the directory name and your access permissions.")]
    Directory(std::ffi::OsString),
    /// Starting Git failed. A missing executable and a missing project require different fixes.
    #[code(2)]
    #[details("Git · git::command::invoke")]
    #[error("cannot launch git {0}")]
    #[reason("The repository tool could not start.")]
    #[solution("Check the Git installation and executable permissions.")]
    Git(String),
    /// Reading the settings path failed. Standalone scans require an existing file.
    #[code(3)]
    #[details("Configuration · std::fs::read_to_string")]
    #[error("could not read configuration file {0:?}")]
    #[reason("The configuration file could not be read.")]
    #[solution("Check read access to .docxiom/config.toml.")]
    ReadSettings(PathBuf),
    /// The named settings write stage failed at the supplied target path.
    #[code(4)]
    #[details("Configuration · {0}")]
    #[error("could not {0} {1:?}")]
    #[reason("The settings could not be saved.")]
    #[solution("Check free space and write access to .docxiom.")]
    SaveSettings(&'static str, PathBuf),
    /// Launching the review script failed, possibly because its interpreter is unavailable.
    #[code(5)]
    #[details("Agent · Command::spawn")]
    #[error("cannot launch agent script")]
    #[reason("The review script could not start.")]
    #[solution("Check the script path, interpreter and executable permissions.")]
    Script,
    /// Resolving a script or policy path failed before the file could be used.
    #[code(6)]
    #[details("Agent · std::fs::canonicalize")]
    #[error("cannot access agent file")]
    #[reason("The selected agent file is unavailable.")]
    #[solution("Check the script or instructions path and read permissions.")]
    AgentFile,
    /// Reading the trusted review policy as UTF-8 failed.
    #[code(7)]
    #[details("Agent · read_policy")]
    #[error("cannot read agent instructions as UTF-8")]
    #[reason("The instructions could not be read as UTF-8.")]
    #[solution("Check file permissions and encoding, or run DocXiom instructions default.")]
    Instructions,
    /// Removing the temporary review directory failed. Note copies may remain on disk.
    #[code(8)]
    #[details("Agent · TempDir::close")]
    #[error("cannot remove review workspace")]
    #[reason("Temporary copies of reviewed notes may remain on disk.")]
    #[solution("Inspect temporary directory permissions and remove leftover review files safely.")]
    Cleanup,
    /// Creating, resolving or populating the isolated review directory failed.
    #[code(9)]
    #[details("Agent · review workspace")]
    #[error("cannot prepare review workspace")]
    #[reason("DocXiom could not prepare temporary copies for the review.")]
    #[solution("Check free space and permissions in the temporary directory.")]
    Workspace,
    /// An agent pipe failed while sending the prompt or receiving the response.
    #[code(10)]
    #[details("Agent · process pipes")]
    #[error("agent communication failed")]
    #[reason("Communication with the review script was interrupted.")]
    #[solution("Check that the script reads the complete prompt and returns its review.")]
    Transport,
    /// Reading the progress file failed. A missing file is valid and never reaches this variant.
    #[code(11)]
    #[details("State · std::fs::read_to_string")]
    #[error("could not read state file {0:?}")]
    #[reason("The saved progress could not be read.")]
    #[solution(
        "Check read access to the state file. Its location is the state setting in .docxiom/config.toml, or .docxiom/state.toml by default."
    )]
    ReadState(PathBuf),
    /// The named progress write stage failed. The previous file is still in place.
    #[code(12)]
    #[details("State · {0}")]
    #[error("could not {0} {1:?}")]
    #[reason("The progress could not be saved. The previous progress is unchanged.")]
    #[solution("Check free space and write access to the state file directory.")]
    SaveState(&'static str, PathBuf),
    /// Resolving the selected progress file or its directory failed.
    #[code(13)]
    #[details("State · std::fs::canonicalize")]
    #[error("cannot access state location")]
    #[reason("The selected state location could not be accessed.")]
    #[solution("Check the directory name and your access permissions.")]
    StateLocation,
    /// Accessing the integration lock, worktree or an edited note failed.
    #[code(14)]
    #[details("Integration · worktree files")]
    #[error("cannot access integration files")]
    #[reason(
        "The files used for the integration could not be accessed. The integrate branch is unchanged."
    )]
    #[solution(
        "Check free space and access to .docxiom, then inspect .docxiom/worktree for partial edits."
    )]
    Integration,
}

impl Operation {
    /// Bind the OS cause to its operation without changing its error kind.
    pub fn failed(self, source: io::Error) -> DocXiomError {
        ErrorContext::Operation(self, Box::new(source.into())).into()
    }

    // Override only the advice that depends on the OS cause.
    fn guidance(&self, cause: &DocXiomError) -> Diagnosis {
        use Operation::*;
        let DocXiomError::Io(source) = cause else {
            return self.diagnose();
        };
        let report = self.diagnose();
        let stage = match (self, source.kind()) {
            (Directory(_), ErrorKind::NotADirectory) => "Filesystem · directory validation",
            _ => report.detail_text().unwrap_or("I/O"),
        };
        let details = os_details(stage, source);
        let report = report.details(details);
        match (self, source.kind()) {
            (Directory(_), ErrorKind::NotFound) => report
                .reason("The specified directory does not exist.")
                .solution("Check the directory name. For a relative path, check which directory you ran DocXiom from."),
            (Directory(_), ErrorKind::PermissionDenied) => report
                .reason("You do not have access to the repository directory.")
                .solution("Check access permissions for the directory and its parents."),
            (Directory(_), ErrorKind::NotADirectory) => report
                .reason("Part of the path is a file.")
                .solution("Choose a directory inside the project."),
            (Git(_), ErrorKind::NotFound) => report
                .reason("The required Git executable could not be found.")
                .solution("Check that Git is installed and available on PATH."),
            (ReadSettings(_), ErrorKind::NotFound) => report
                .reason("No settings file was found in the current directory.")
                .solution("Run DocXiom from your configured directory or start with DocXiom set <PATH>."),
            (ReadSettings(_), ErrorKind::InvalidData) => report
                .reason("The settings file is not valid UTF-8.")
                .solution("Save .docxiom/config.toml as UTF-8."),
            (SaveSettings(..), ErrorKind::AlreadyExists) => report
                .reason("A temporary settings file already exists.")
                .solution("Check for another writer or an interrupted save before changing .docxiom/config.toml.tmp."),
            (ReadState(_), ErrorKind::InvalidData) => report
                .reason("The state file is not valid UTF-8.")
                .solution("Save the state file as UTF-8."),
            (SaveState(..), ErrorKind::AlreadyExists) => report
                .reason("A temporary state file already exists. The previous progress is unchanged.")
                .solution("Check for another writer or an interrupted save before removing the .toml.tmp file beside the state file."),
            (StateLocation, ErrorKind::NotFound) => report
                .reason("The directory for the state file does not exist.")
                .solution("Create the directory first or run DocXiom state path default."),
            (AgentFile, ErrorKind::NotFound) => report.reason("The selected agent file does not exist."),
            (Script, ErrorKind::NotFound) => report.reason("The script or its interpreter could not be found."),
            (_, ErrorKind::PermissionDenied) if !matches!(self, Cleanup) => report.reason("Access was denied for this operation."),
            _ => report,
        }
    }
}

impl DocXiomError {
    /// Follow nested causes without losing the outer error.
    pub fn primary(&self) -> &Self {
        match self {
            Self::Context(
                ErrorContext::Scope(_, e)
                | ErrorContext::Operation(_, e)
                | ErrorContext::Secondary(e, ..),
            ) => e.primary(),
            other => other,
        }
    }

    /// Inspect a secondary failure before deciding whether retrying is safe.
    pub fn cleanup(&self) -> Option<&Self> {
        match self {
            Self::Context(ErrorContext::Secondary(_, _, cleanup)) => Some(cleanup),
            Self::Context(ErrorContext::Scope(_, e) | ErrorContext::Operation(_, e)) => e.cleanup(),
            _ => None,
        }
    }

    /// Identify a failed scan stage using a short public label.
    pub(crate) fn scoped(self, name: Option<&str>) -> Self {
        let scope = match name {
            None => "Knowledge base".to_owned(),
            Some(name) => {
                label(name).map_or_else(|| "Source".to_owned(), |name| format!("Source {name}"))
            }
        };
        ErrorContext::Scope(scope, Box::new(self)).into()
    }
}

/// Preserve both failures and warn that a retry requires state inspection.
pub fn with_secondary(
    source: DocXiomError,
    context: &'static str,
    cleanup: impl Into<DocXiomError>,
) -> DocXiomError {
    ErrorContext::Secondary(Box::new(source), context, Box::new(cleanup.into())).into()
}
