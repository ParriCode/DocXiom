//! Command-line argument parsing, dispatch and terminal presentation.

pub mod args;
pub mod console;

mod commands;

pub use args::{AgentCommands, Cli, Commands, ScanArgs, StateCommands};
pub use commands::{execute, help, write_result};

/// Compatibility alias for callers that still need typed errors. Dispatch returns `errxiom::Result`.
pub type CommandResult<T> = std::result::Result<T, crate::error::CliError>;
