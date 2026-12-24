//! Failures at the command boundary. Codes 3 and 5 are retired and stay reserved.

use super::{DocXiomError, os_details};
use errxiom::{Diagnose, Diagnosis};
use std::io::{self, ErrorKind};
use thiserror::Error;

/// Command failures and delegated library errors.
///
/// `?` wraps a [`DocXiomError`] in [`Self::Library`]. ErrXiom forwards the
/// complete diagnosis while `Error::source` retains the domain error.
#[derive(Debug, Error, Diagnose)]
#[category("CLI")]
pub enum CliError {
    /// Preserve the underlying domain code and report across command dispatch.
    #[diagnose(transparent)]
    #[error("{0}")]
    Library(#[from] DocXiomError),
    /// Clap rejected the command before dispatch. The parser supplies usage guidance.
    #[code(1)]
    #[error("invalid arguments")]
    Arguments,
    /// Writing stdout failed. The consumer may already have received partial output.
    #[code(2)]
    #[error("stdout write failed")]
    #[details("{details}")]
    #[reason("Writing the result failed. Output may be incomplete.")]
    #[solution("Check that the destination has space and the receiving program is still reading.")]
    Output {
        /// Safe stream label and OS facts.
        details: String,
    },
    /// The generated shell completion bytes could not be decoded as UTF-8.
    #[code(6)]
    #[error("invalid completion encoding")]
    #[reason("The generated completion script is not valid UTF-8.")]
    #[solution("Check the selected shell and report the failure with the DocXiom version.")]
    #[details("Clap · completion generation")]
    Completion,
    /// Without a handler, Ctrl+C could leave the agent running on its own.
    #[code(7)]
    #[error("signal handler unavailable")]
    #[reason("DocXiom could not prepare a safe stop with Ctrl+C. No integration was started.")]
    #[solution("Use DocXiom integrate for a single cycle.")]
    #[details("ctrlc · set_handler")]
    Signal,
}

impl CliError {
    /// Select recovery advice for stdout without exposing the OS message.
    pub fn output(source: &io::Error) -> Diagnosis {
        let report = Self::Output {
            details: os_details("stdout", source),
        }
        .diagnose();
        match source.kind() {
            ErrorKind::StorageFull => report
                .reason("The output destination is full. Output may be incomplete.")
                .solution("Free space or choose another output destination."),
            ErrorKind::BrokenPipe => report
                .reason("The receiving program closed the pipe. Output may be incomplete.")
                .solution("Check the receiving program or redirect the result to a file."),
            _ => report,
        }
    }
}
