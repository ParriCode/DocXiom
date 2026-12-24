//! Typed command-line arguments shared by parsing, help and shell completion.

use crate::error::CliError;
use clap::{Args, Parser, Subcommand};
use clap_complete::Shell;
use errxiom::{Diagnose, Diagnosis};
use std::path::PathBuf;

/// Review committed Git changes against a Markdown knowledge base.
#[derive(Debug, Parser)]
#[command(name = "DocXiom", version)]
pub struct Cli {
    /// Include safe technical details when a command fails.
    #[arg(short, long, global = true)]
    pub verbose: bool,
    /// The dispatcher displays help when no command is supplied.
    #[command(subcommand)]
    pub command: Option<Commands>,
}

/// Top-level DocXiom commands.
#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Register a local source repository.
    Add {
        /// Directory inside the Git working tree.
        #[arg(value_hint = clap::ValueHint::DirPath)]
        path: PathBuf,
    },
    /// Select the knowledge repository.
    Set {
        /// Directory inside the Markdown repository.
        #[arg(value_hint = clap::ValueHint::DirPath)]
        path: PathBuf,
    },
    /// List the knowledge base and registered sources.
    List,
    /// Inspect committed changes and rank related notes.
    Scan(ScanArgs),
    /// Configure the external review agent.
    #[command(subcommand)]
    Agent(AgentCommands),
    /// Inspect saved progress or choose where it is stored.
    #[command(subcommand)]
    State(StateCommands),
    /// Shortcut for agent instructions.
    Instructions(InstructionsArgs),
    /// Update affected notes on the integrate branch.
    Integrate,
    /// Repeat integrate until a failure or Ctrl+C.
    Run {
        /// Minutes to wait after each cycle.
        #[arg(long, value_name = "MINUTES", default_value_t = 30, value_parser = clap::value_parser!(u32).range(1..))]
        every: u32,
    },
    /// Generate a shell completion script.
    Completions {
        /// Target shell.
        #[arg(value_enum)]
        shell: Shell,
    },
}

/// Scan options. Without an explicit mode, the terminal determines the format.
#[derive(Debug, Args)]
pub struct ScanArgs {
    /// Compare each source against this revision, ignoring saved progress.
    #[arg(long, value_name = "REV", value_parser = clap::builder::NonEmptyStringValueParser::new())]
    pub since: Option<String>,
    /// Print a formatted report.
    #[arg(long, group = "output")]
    pub pretty: bool,
    /// Print raw TOON evidence.
    #[arg(long, group = "output")]
    pub toon: bool,
    /// Request a read-only review from the configured agent.
    #[arg(long, group = "output")]
    pub agent: bool,
}

/// Persistent agent settings.
#[derive(Debug, Subcommand)]
pub enum AgentCommands {
    /// Display the current settings.
    Show,
    /// Select a trusted executable.
    Script {
        /// Path to the agent adapter.
        #[arg(value_hint = clap::ValueHint::FilePath)]
        path: PathBuf,
    },
    /// Select a custom policy or restore the bundled instructions.
    Instructions(InstructionsArgs),
    /// Select the provider model.
    Model {
        /// Model identifier, or `default` to let the provider choose.
        name: String,
    },
    /// Select the reasoning effort.
    Effort {
        /// Level accepted by the provider, such as `low`, or `default` to let it choose.
        level: String,
    },
    /// Set the maximum execution time.
    Timeout {
        /// Positive number of seconds representable in TOML.
        #[arg(value_parser = clap::value_parser!(u64).range(1..=i64::MAX as u64))]
        seconds: u64,
    },
}

/// Progress file settings. Commands never change recorded commits.
#[derive(Debug, Subcommand)]
pub enum StateCommands {
    /// Display the file location and the last processed commits.
    Show,
    /// Select the progress file.
    Path {
        /// File path or "default" for state.toml beside the configuration.
        #[arg(value_name = "PATH|default", value_hint = clap::ValueHint::FilePath)]
        path: PathBuf,
    },
}

/// Policy selection shared by both instruction commands.
#[derive(Debug, Args)]
pub struct InstructionsArgs {
    /// Path to a policy file or "default" for the bundled policy.
    #[arg(value_name = "PATH|default", value_hint = clap::ValueHint::FilePath)]
    pub path: PathBuf,
}

/// Explain parser errors without echoing argument values or raw Clap usage.
pub fn arguments(
    kind: clap::error::ErrorKind,
    unknown: bool,
    command: Option<&str>,
    timeout: bool,
) -> Diagnosis {
    use clap::error::ErrorKind::*;
    let (why, fix) = match (kind, command) {
        (InvalidUtf8, _) | (_, None) => (
            "An argument is not valid UTF-8.",
            "Use UTF-8 for command names and text arguments.",
        ),
        _ if unknown => (
            "The first argument is an unknown command.",
            "Run DocXiom --help to see available commands.",
        ),
        (ArgumentConflict, Some("scan")) => (
            "The selected output modes cannot be combined.",
            "Use only one of --pretty, --toon or --agent.",
        ),
        (UnknownArgument, _) => (
            "This command does not accept one of the supplied arguments.",
            "Check the command options with --help. Quote paths containing spaces.",
        ),
        (_, Some("add" | "set")) => (
            "This command requires one directory.",
            "Provide one directory path. Quote it if it contains spaces.",
        ),
        (_, Some("agent")) if timeout => (
            "The timeout must be a positive whole number of seconds.",
            "For example, run DocXiom agent timeout 300.",
        ),
        (_, Some("scan")) => (
            "The scan options are incomplete or invalid.",
            "Check DocXiom scan --help. Supply a revision after --since.",
        ),
        (_, Some("agent")) => (
            "The agent command or its arguments are incomplete or invalid.",
            "Run DocXiom agent --help to check the available settings.",
        ),
        (_, Some("run")) => (
            "The interval must be a positive whole number of minutes.",
            "For example, run DocXiom run --every 30.",
        ),
        (_, Some("state")) => (
            "The state command or its arguments are incomplete or invalid.",
            "Run DocXiom state --help to check the available settings.",
        ),
        _ => (
            "The supplied arguments do not match the command.",
            "Run DocXiom help <COMMAND> to check its arguments.",
        ),
    };
    let action = match command {
        Some("add") => "Could not add repository",
        Some("set") => "Could not select the knowledge base",
        Some("scan") => "Could not start the scan",
        Some("agent") if timeout => "Could not set the agent timeout",
        Some("agent" | "instructions") => "Could not process the agent settings",
        Some("run") => "Could not start the periodic integration",
        Some("state") => "Could not process the state settings",
        _ => "Could not process the command",
    };
    CliError::CLI_001
        .diagnose()
        .reason(why)
        .solution(fix)
        .failure(action)
        .details(format!("Clap · Cli::try_parse_from · {kind:?}"))
}
