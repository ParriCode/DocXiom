//! Typed failures with ErrXiom guidance. Technical Display output, parser sources
//! and subprocess buffers can contain private data and must stay out of logs.
//!
//! Match [`DocXiomError::primary`] to choose a recovery action. Call
//! [`Diagnose::diagnose`] on the outer error to retain source labels and
//! cleanup failures. The CLI supplies the action and selects detail visibility.

use errxiom::{Diagnose, Diagnosis, ErrorCode};
use std::borrow::Cow;
use std::{
    io::{self, ErrorKind},
    path::PathBuf,
    process::ExitStatus,
    str::Utf8Error,
};
use thiserror::Error;

/// Result of a library operation.
pub type Result<T> = std::result::Result<T, DocXiomError>;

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
    /// A panic poisoned the configuration lock. Check persisted state before retrying.
    #[code(5)]
    #[error("configuration lock poisoned")]
    #[reason("The settings may be inconsistent after an interrupted update.")]
    #[solution("Check .docxiom/config.toml before restarting DocXiom.")]
    #[details("Configuration · RwLock poisoned")]
    Lock,
    /// The generated shell completion bytes could not be decoded as UTF-8.
    #[code(6)]
    #[error("invalid completion encoding")]
    #[reason("The generated completion script is not valid UTF-8.")]
    #[solution("Check the selected shell and report the failure with the DocXiom version.")]
    #[details("Clap · completion generation")]
    Completion,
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
    /// A repository precondition or Git subprocess failed.
    Git(#[from] GitError),
    /// An agent setting, process or response failed validation.
    Agent(#[from] AgentError),
    /// A committed Markdown path, body or header could not be decoded.
    Document(#[from] DocumentError),
    /// The scan could not collect evidence or encode the report.
    Analysis(#[from] AnalysisError),
    /// Additional facts about the operation, kept until the caller requests a diagnosis.
    Context(#[from] ErrorContext),
}

/// A typed cause with enough context to choose recovery and explain the failure.
/// Inspect [`DocXiomError::primary`] and [`DocXiomError::cleanup`] before retrying.
#[derive(Debug, Error)]
#[error("{0}")]
pub struct ErrorContext(#[source] Cause);

// Only Scope contains a validated public label. Stage and Secondary can
// contain private paths and must stay out of user-facing diagnostics.
#[derive(Debug, Error)]
#[error("{0}: {1}")]
enum Cause {
    Stage(String, #[source] Box<DocXiomError>),
    Scope(String, #[source] Box<DocXiomError>),
    Operation(Operation, #[source] Box<DocXiomError>),
    #[error("{0}. {1}: {2}")]
    Secondary(#[source] Box<DocXiomError>, &'static str, Box<DocXiomError>),
}

impl ErrorContext {
    fn inner(&self) -> &DocXiomError {
        match &self.0 {
            Cause::Stage(_, e)
            | Cause::Scope(_, e)
            | Cause::Operation(_, e)
            | Cause::Secondary(e, ..) => e,
        }
    }
}

// ErrXiom assembles the report on demand. A code lookup never formats text.
impl Diagnose for ErrorContext {
    fn code(&self) -> &'static ErrorCode {
        match &self.0 {
            Cause::Operation(op, _) => op.code(),
            _ => self.inner().code(),
        }
    }

    fn reason(&self) -> Option<Cow<'static, str>> {
        self.diagnose().reason
    }

    fn solution(&self) -> Option<Cow<'static, str>> {
        self.diagnose().solution
    }

    fn details(&self) -> Option<String> {
        self.diagnose().technical?.details.map(String::from)
    }

    fn diagnose(&self) -> Diagnosis {
        match &self.0 {
            Cause::Stage(..) => self.inner().diagnose(),
            Cause::Operation(op, e) => op.guidance(e),
            Cause::Scope(scope, e) => {
                let mut report = e.diagnose();
                report.reason = report
                    .reason
                    .map(|reason| format!("{scope}: {reason}").into());
                report
            }
            Cause::Secondary(e, _, cleanup) => {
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
}

impl Operation {
    /// Bind the OS cause to its operation without changing its error kind.
    pub fn failed(self, source: io::Error) -> DocXiomError {
        ErrorContext(Cause::Operation(self, Box::new(source.into()))).into()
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
            (AgentFile, ErrorKind::NotFound) => report.reason("The selected agent file does not exist."),
            (Script, ErrorKind::NotFound) => report.reason("The script or its interpreter could not be found."),
            (_, ErrorKind::PermissionDenied) if !matches!(self, Cleanup) => report.reason("Access was denied for this operation."),
            _ => report,
        }
    }
}

/// Configuration validation and persistence failures.
#[derive(Debug, Error, Diagnose)]
#[category("CFG")]
pub enum ConfigError {
    /// The settings did not parse or did not match the expected TOML schema.
    #[code(1)]
    #[details("TOML · DocxiomConfig::parse_config")]
    #[reason("The settings contain invalid TOML or incompatible values{location}.")]
    #[solution("Check the syntax and field types in .docxiom/config.toml.")]
    #[error("configuration file '{}' has invalid TOML or incompatible configuration values{location}.", path.display())]
    Toml {
        /// Settings file being decoded. Keep the full path out of diagnostics.
        path: PathBuf,
        /// Safe location suffix for the diagnostic.
        location: String,
        /// One-based input line when the parser supplied a usable span.
        line: Option<usize>,
        /// Parser failure that may quote private configuration values.
        #[source]
        source: Box<toml::de::Error>,
    },
    /// Encoding settings as TOML failed before the replacement was written.
    #[code(2)]
    #[details("TOML · DocxiomConfig::save")]
    #[reason("The settings could not be converted to TOML.")]
    #[solution("Check that repository and agent paths are valid UTF-8.")]
    #[error("could not serialize configuration")]
    Serialize(#[source] toml::ser::Error),
    /// The settings violate a configuration invariant described by the static label.
    #[code(3)]
    #[details("Configuration · validation")]
    #[reason("The configuration is invalid. {0}")]
    #[solution("Correct the indicated setting in .docxiom/config.toml.")]
    #[error("invalid configuration: {0}")]
    Invalid(&'static str),
    /// An agent setting name or value was rejected before persistence.
    #[code(4)]
    #[details("Configuration · set_agent_option")]
    #[reason("Invalid agent setting. {0}")]
    #[solution("Run DocXiom agent --help to check the accepted values.")]
    #[error("{0}")]
    InvalidOption(&'static str),
    /// The canonical root already belongs to a source or the knowledge base.
    #[code(5)]
    #[details("Configuration · add_repository")]
    #[reason("This repository is already registered.")]
    #[solution("Run DocXiom list to check its current role.")]
    #[error("repository already registered")]
    DuplicateRepository,
}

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
}

/// Errors reading committed Markdown. VaultDB diagnostics can include YAML values.
#[derive(Debug, Error, Diagnose)]
#[category("DOC")]
pub enum DocumentError {
    /// VaultDB rejected the YAML header of a committed note.
    #[code(1)]
    #[details("VaultDB · parse_frontmatter")]
    #[reason("A note has invalid YAML frontmatter.{note}")]
    #[solution("Check indentation, keys and quotes in the note header.")]
    #[error("invalid YAML frontmatter in {path:?}")]
    Frontmatter {
        /// Bounded note label with no directory components.
        note: String,
        /// Repository-relative path of the affected note.
        path: PathBuf,
        /// VaultDB parser failure. Its text may include private YAML values.
        #[source]
        source: Box<vaultdb_core::VaultdbError>,
    },
    /// The note body could not be decoded without replacing invalid bytes.
    #[code(2)]
    #[details("Markdown · {source}")]
    #[reason("A Markdown note is not valid UTF-8.{note}")]
    #[solution("Save the note as UTF-8 and commit the corrected version.")]
    #[error("Markdown {path:?} is not valid UTF-8 at byte {}", source.valid_up_to())]
    Encoding {
        /// Bounded note label with no directory components.
        note: String,
        /// Repository-relative path of the affected note.
        path: PathBuf,
        /// UTF-8 failure location without a copy of the note.
        #[source]
        source: Utf8Error,
    },
    /// A committed Markdown path cannot be represented as UTF-8.
    #[code(3)]
    #[details("Markdown path · {0}")]
    #[reason("A Markdown file name is not valid UTF-8.")]
    #[solution("Rename the file using UTF-8 and commit the change.")]
    #[error("Markdown path is not valid UTF-8")]
    Path(#[source] Utf8Error),
}

/// Failures preparing evidence or encoding a review payload.
#[derive(Debug, Error, Diagnose)]
#[category("SCAN")]
pub enum AnalysisError {
    /// A required repository has no HEAD commit to pin for the scan.
    #[code(1)]
    #[details("Analysis · head")]
    #[reason("The repository has no commits to inspect.")]
    #[solution("Select a repository with committed content or create its first commit.")]
    #[error("no commits in repository")]
    NoCommits,
    /// No documentation repository was selected before analysis.
    #[code(2)]
    #[details("Analysis · knowledge base selection")]
    #[reason("No knowledge base is selected.")]
    #[solution("Run DocXiom set <PATH> to select the documentation directory.")]
    #[error("missing knowledge repository")]
    MissingKnowledgeBase,
    /// The configuration contains no code sources to compare.
    #[code(3)]
    #[details("Analysis · source selection")]
    #[reason("No source repositories are registered.")]
    #[solution("Run DocXiom add <PATH> to register a source.")]
    #[error("no registered sources")]
    MissingSources,
    /// The committed patch contains invalid UTF-8. No partial evidence is returned.
    #[code(4)]
    #[details("Analysis · changed_lines · {0}")]
    #[reason("The changed text is not valid UTF-8.")]
    #[solution("Check the encoding of the changed files in both revisions.")]
    #[error("Git patch is not valid UTF-8 at byte {}", .0.valid_up_to())]
    PatchEncoding(#[source] Utf8Error),
    /// A changed source path cannot be represented in the text report.
    #[code(5)]
    #[details("Analysis · build_report")]
    #[reason("A changed file name is not valid UTF-8.")]
    #[solution("Check file names in the selected revisions.")]
    #[error("changed file path is not valid UTF-8")]
    PathEncoding,
    /// A selected record lacks the committed text needed for the review workspace.
    #[code(6)]
    #[details("Analysis · review")]
    #[reason("The selected note has no available text.")]
    #[solution("Check that the note exists in the analyzed revision.")]
    #[error("missing committed note text")]
    MissingNote,
    /// TOON serialization failed while preparing a report or workspace index.
    #[code(7)]
    #[details("Analysis · TOON serialization")]
    #[reason("The report could not be converted to TOON.")]
    #[solution("Inspect the report with DocXiom scan --pretty.")]
    #[error("could not serialize TOON")]
    Toon(#[source] Box<serde_toon::Error>),
}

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
    #[details("Agent · analysis::review")]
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

impl DocXiomError {
    /// Follow nested causes without losing the outer error.
    pub fn primary(&self) -> &Self {
        match self {
            Self::Context(context) => context.inner().primary(),
            other => other,
        }
    }

    /// Inspect a secondary failure before deciding whether retrying is safe.
    pub fn cleanup(&self) -> Option<&Self> {
        match self {
            Self::Context(ErrorContext(Cause::Secondary(_, _, cleanup))) => Some(cleanup),
            Self::Context(context) => context.inner().cleanup(),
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
        ErrorContext(Cause::Scope(scope, Box::new(self))).into()
    }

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
            | Self::Config(ConfigError::InvalidOption(_))
            | Self::Agent(AgentError::MissingScript | AgentError::ExpectedFile) => InvalidInput,
            Self::Agent(AgentError::Unsupported) => Unsupported,
            Self::Agent(AgentError::Timeout(_)) => TimedOut,
            Self::Agent(AgentError::NotExecutable) => PermissionDenied,
            Self::Agent(AgentError::Workspace) => NotADirectory,
            Self::Git(GitError::Command { .. })
            | Self::Agent(AgentError::Failed { .. })
            | Self::Config(ConfigError::Serialize(_))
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

/// Preserve the typed cause while recording the stage for technical inspection.
pub fn with_context(source: impl Into<DocXiomError>, context: impl Into<String>) -> DocXiomError {
    ErrorContext(Cause::Stage(context.into(), Box::new(source.into()))).into()
}

/// Preserve both failures and warn that a retry requires state inspection.
pub fn with_secondary(
    source: DocXiomError,
    context: &'static str,
    cleanup: impl Into<DocXiomError>,
) -> DocXiomError {
    ErrorContext(Cause::Secondary(
        Box::new(source),
        context,
        Box::new(cleanup.into()),
    ))
    .into()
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
fn os_details(stage: &str, err: &io::Error) -> String {
    let mut text = format!("{stage} · {:?}", err.kind());
    if let Some(code) = err.raw_os_error() {
        text.push_str(&format!(" · OS code {code}"));
    }
    text
}
