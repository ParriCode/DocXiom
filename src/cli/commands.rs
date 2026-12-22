//! Dispatch validated Clap commands and write user-facing results.
use super::args::{AgentCommands, Cli, Commands};
use super::console;
use crate::scan;
use crate::{DocXiomError, Result, config, error::CliError};
use clap::CommandFactory;
use std::{
    ffi::OsStr,
    io::{self, Write},
    sync::RwLockWriteGuard,
};
use tracing::info;

impl Cli {
    /// Name the user action without including argument values.
    pub fn failure_action(&self) -> &'static str {
        match &self.command {
            Some(Commands::Add { .. }) => "Could not add repository",
            Some(Commands::Set { .. }) => "Could not select the knowledge base",
            Some(Commands::List) => "Could not list repositories",
            Some(Commands::Scan(args)) if args.agent => "Could not review the scan",
            Some(Commands::Scan(_)) => "Could not complete the scan",
            Some(Commands::Agent(AgentCommands::Show)) => "Could not show agent settings",
            Some(Commands::Agent(AgentCommands::Script { .. })) => {
                "Could not select the agent script"
            }
            Some(Commands::Agent(AgentCommands::Timeout { .. })) => {
                "Could not set the agent timeout"
            }
            Some(Commands::Agent(AgentCommands::Instructions(_)) | Commands::Instructions(_)) => {
                "Could not select agent instructions"
            }
            Some(Commands::Completions { .. }) => "Could not generate completions",
            Some(Commands::Integrate) => "Could not preview integration",
            Some(Commands::Run) => "Could not preview the schedule",
            None => "Could not display command help",
        }
    }
}

/// Dispatch exactly one command per invocation.
///
/// Configuration commands may create or update settings. An explicit agent
/// review can launch the configured executable.
///
/// # Errors
/// Propagates configuration, analysis, agent and output failures. Check the
/// resulting state before retrying a command that may have written data.
pub fn execute(cli: Cli) -> Result<()> {
    match cli.command {
        None => help(),
        Some(Commands::Add { path }) => {
            config_writer()?.add_repository(path)?;
            info!("Repository added.");
            Ok(())
        }
        Some(Commands::Set { path }) => {
            if config_writer()?.set_database(path)? {
                info!("Knowledge database set.");
            }
            Ok(())
        }
        Some(Commands::List) => list_repositories(),
        Some(Commands::Scan(args)) => {
            let context = scan::scan(args)?;
            write_result(format_args!("{context}"))
        }
        Some(Commands::Agent(action)) => configure_agent(action),
        Some(Commands::Instructions(args)) => configure_agent(AgentCommands::Instructions(args)),
        Some(Commands::Integrate) => {
            scan::integrate();
            Ok(())
        }
        Some(Commands::Run) => {
            scan::run();
            Ok(())
        }
        Some(Commands::Completions { shell }) => {
            // Generate in memory so stdout failures propagate through write_result.
            let mut output = Vec::new();
            clap_complete::generate(shell, &mut Cli::command(), "DocXiom", &mut output);
            let script = String::from_utf8(output).map_err(CliError::Completion)?;
            write_result(format_args!("{}", script.trim_end()))
        }
    }
}

/// Write top-level help without loading configuration.
///
/// # Errors
/// Returns an output error if stdout cannot accept the complete help text.
pub fn help() -> Result<()> {
    let help = Cli::command().render_help();
    write_result(format_args!("{}", help.to_string().trim_end()))
}

fn config_writer() -> Result<RwLockWriteGuard<'static, config::DocxiomConfig>> {
    Ok(shared_config()?.write().map_err(|_| CliError::Lock)?)
}

/// Propagate stream failures even when a downstream consumer closes early.
///
/// # Errors
/// Returns [`CliError::Output`] on a failed write, possibly after partial output.
pub fn write_result(result: std::fmt::Arguments<'_>) -> Result<()> {
    writeln!(io::stdout().lock(), "{result}").map_err(CliError::Output)?;
    Ok(())
}

fn shared_config() -> Result<&'static std::sync::RwLock<config::DocxiomConfig>> {
    config::DocxiomConfig::instance().map_err(DocXiomError::Cached)
}

/// Print registered roots, highlighting the knowledge repository.
fn list_repositories() -> Result<()> {
    let config = shared_config()?.read().map_err(|_| CliError::Lock)?;
    if console::interactive() {
        return write_result(format_args!("{}", console::repositories(&config)));
    }
    if let Some(path) = &config.git_knowledge_database {
        write_result(format_args!("- [knowledge base]: {}", path.display()))?;
    } else if config.git_repositories.is_empty() {
        write_result(format_args!("No repositories configured."))?;
    }
    for repo in &config.git_repositories {
        write_result(format_args!("- {}: {}", repo.name, repo.path.display()))?;
    }
    Ok(())
}

/// Inspect or update settings without invoking an agent.
fn configure_agent(action: AgentCommands) -> Result<()> {
    match action {
        AgentCommands::Show => {
            let settings = shared_config()?
                .read()
                .map_err(|_| CliError::Lock)?
                .agent
                .clone()
                .unwrap_or_default();
            let script = if settings.script.as_os_str().is_empty() {
                "not configured".to_owned()
            } else {
                settings.script.display().to_string()
            };
            if console::interactive() {
                return write_result(format_args!(
                    "{}\n  Script         {}\n  Instructions   {}\n  Timeout        {} s",
                    console::heading("Agent settings"),
                    console::safe(&script),
                    console::safe(&settings.instructions.display().to_string()),
                    settings.timeout
                ));
            }
            write_result(format_args!(
                "Script: {script}\nInstructions: {}\nTimeout: {} s",
                settings.instructions.display(),
                settings.timeout
            ))
        }
        AgentCommands::Script { path } => save_option("script", path.as_os_str()),
        AgentCommands::Instructions(args) => save_option("instructions", args.path.as_os_str()),
        AgentCommands::Timeout { seconds } => {
            save_option("timeout", OsStr::new(&seconds.to_string()))
        }
    }
}

fn save_option(option: &str, value: &OsStr) -> Result<()> {
    config_writer()?.set_agent_option(option, value)?;
    info!("Agent settings saved.");
    Ok(())
}
