//! Typed command-line arguments shared by parsing, help and shell completion.

use clap::{Args, Parser, Subcommand};
use clap_complete::Shell;
use std::path::PathBuf;

/// Review committed Git changes against a Markdown knowledge base.
#[derive(Debug, Parser)]
#[command(name = "DocXiom", version)]
pub struct Cli {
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
    /// Shortcut for agent instructions.
    Instructions(InstructionsArgs),
    /// Preview one integration cycle.
    Integrate,
    /// Preview one scheduled cycle.
    Run,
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
    /// Compare each source against this revision.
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
    /// Set the maximum execution time.
    Timeout {
        /// Positive number of seconds representable in TOML.
        #[arg(value_parser = clap::value_parser!(u64).range(1..=i64::MAX as u64))]
        seconds: u64,
    },
}

/// Policy selection shared by both instruction commands.
#[derive(Debug, Args)]
pub struct InstructionsArgs {
    /// Path to a policy file or "default" for the bundled policy.
    #[arg(value_name = "PATH|default", value_hint = clap::ValueHint::FilePath)]
    pub path: PathBuf,
}
