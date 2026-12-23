//! Review script failures.

use errxiom::Diagnose;
use std::str::Utf8Error;
use thiserror::Error;

/// External agent configuration, process and protocol failures.
#[derive(Debug, Error, Diagnose)]
#[category("AGENT")]
pub enum AgentError {
    /// The script exited unsuccessfully or received a signal. Inspect its status before retrying.
    #[code(1)]
    #[details("Agent · agent::execute · {source}")]
    #[reason("The review script stopped unsuccessfully.")]
    #[solution("{solution}")]
    #[error("{source}")]
    Failed {
        /// Status-specific advice without script output.
        solution: &'static str,
        /// Process status and bounded private diagnostics.
        #[source]
        source: AgentFailure,
    },
    /// The process exceeded the supplied deadline in seconds. Detached children may survive.
    #[code(2)]
    #[details("Agent · agent::execute · timeout {0}s")]
    #[reason("The review exceeded the {0} second limit.")]
    #[solution("Check the provider and adjust DocXiom agent timeout <SECONDS> if needed.")]
    #[error("agent execution timed out after {0} seconds")]
    Timeout(u64),
    /// The response exceeded the 4 MiB limit. No truncated review is returned.
    #[code(3)]
    #[details("Agent · stdout limit")]
    #[reason("The review exceeded the 4 MiB output limit.")]
    #[solution("Configure the script to return a shorter review.")]
    #[error("agent stdout exceeds 4 MiB")]
    OutputLimit,
    /// The script returned bytes that cannot be decoded as UTF-8.
    #[code(4)]
    #[details("Agent · stdout decoding · {0}")]
    #[reason("The review is not valid UTF-8.")]
    #[solution("Configure the script to write UTF-8 text.")]
    #[error("agent stdout must be UTF-8")]
    Encoding(#[source] Utf8Error),
    /// The script succeeded but its review contained only whitespace or no text.
    #[code(5)]
    #[details("Agent · workflow::review")]
    #[reason("The agent returned an empty review.")]
    #[solution("Check that the script writes its review to standard output.")]
    #[error("agent returned an empty review")]
    EmptyReview,
    /// The selected script has no executable permission bits on Unix.
    #[code(6)]
    #[details("Agent · script_path")]
    #[reason("The selected script is not executable.")]
    #[solution("Check the script permissions and select a trusted executable.")]
    #[error("agent script is not executable")]
    NotExecutable,
    /// The supplied review workspace did not resolve to a directory.
    #[code(7)]
    #[details("Agent · workspace validation")]
    #[reason("The review workspace is not a directory.")]
    #[solution("Check the temporary directory settings.")]
    #[error("invalid agent workspace")]
    Workspace,
    /// The selected policy contains no non-whitespace instructions.
    #[code(8)]
    #[details("Agent · read_policy")]
    #[reason("The instructions file is empty.")]
    #[solution("Select a non-empty file or run DocXiom instructions default.")]
    #[error("agent instructions are empty")]
    EmptyInstructions,
    /// An agent review was requested before a script was configured.
    #[code(9)]
    #[details("Agent · script selection")]
    #[reason("No review script is configured.")]
    #[solution("Run DocXiom agent script <PATH> to select a trusted executable.")]
    #[error("missing agent script")]
    MissingScript,
    /// The script or policy path did not identify a regular file.
    #[code(10)]
    #[details("Agent · regular_file")]
    #[reason("The selected path is not a regular file.")]
    #[solution("Choose a file instead of a directory.")]
    #[error("expected a regular file")]
    ExpectedFile,
    /// The current platform does not support Unix agent execution.
    #[code(11)]
    #[details("Agent · platform support")]
    #[reason("Agent reviews require a Unix environment.")]
    #[solution("Run DocXiom scan without --agent or use a Unix environment.")]
    #[error("agent review requires Unix")]
    Unsupported,
}

impl From<AgentFailure> for AgentError {
    fn from(source: AgentFailure) -> Self {
        let solution = match source.status.code() {
            Some(127) => "Check that the provider is installed and available on PATH.",
            Some(126) => "Check the provider executable permissions.",
            _ => "Check the provider configuration and script permissions.",
        };
        Self::Failed { solution, source }
    }
}

/// A failed script exit.
/// Display feeds ErrXiom technical details. Keep it limited to process status.
/// Debug must also omit untrusted stderr.
#[derive(Error)]
#[error("agent failed ({status})")]
pub struct AgentFailure {
    /// Exit code or signal from the operating system.
    pub status: std::process::ExitStatus,
    /// First 8 KiB of stderr. May contain secrets. Never log verbatim.
    pub stderr: Vec<u8>,
    /// Whether additional diagnostic bytes were discarded.
    pub truncated: bool,
}

impl std::fmt::Debug for AgentFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(self, f)
    }
}
