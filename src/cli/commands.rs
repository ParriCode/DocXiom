//! Dispatch validated Clap commands and write user-facing results.
use super::{AgentCommands, Cli, Commands, console};
use crate::{Diagnose, config, error::CliError, scan};
use clap::CommandFactory;
use errxiom::{Result, ResultExt};
use std::{
    ffi::OsStr,
    io::{self, Write},
    sync::RwLockWriteGuard,
};
use tracing::info;

/// Dispatch exactly one command per invocation.
///
/// Configuration commands may create or update settings. An explicit agent
/// review can launch the configured executable.
///
/// # Errors
/// Propagates configuration, analysis, agent and output failures. Check the
/// resulting state before retrying a command that may have written data.
pub fn execute(cli: Cli) -> Result<()> {
    let Some(command) = cli.command else {
        return help().context("Could not display command help");
    };
    match command {
        Commands::Add { path } => {
            config_writer()
                .and_then(|mut config| config.add_repository(path).diagnose())
                .context("Could not add repository")?;
            info!("Repository added.");
        }
        Commands::Set { path } => {
            if config_writer()
                .and_then(|mut config| config.set_database(path).diagnose())
                .context("Could not select the knowledge base")?
            {
                info!("Knowledge database set.");
            }
        }
        Commands::List => list_repositories().context("Could not list repositories")?,
        Commands::Scan(args) => {
            let action = if args.agent {
                "Could not review the scan"
            } else {
                "Could not complete the scan"
            };
            scan::scan(args)
                .diagnose()
                .and_then(|report| write_result(format_args!("{report}")))
                .context(action)?;
        }
        Commands::Agent(action) => configure_agent(action)?,
        Commands::Instructions(args) => configure_agent(AgentCommands::Instructions(args))?,
        Commands::Integrate => scan::integrate(),
        Commands::Run => scan::run(),
        Commands::Completions { shell } => {
            // Generate in memory so stdout failures propagate through write_result.
            let mut output = Vec::new();
            clap_complete::generate(shell, &mut Cli::command(), "DocXiom", &mut output);
            let script = String::from_utf8(output)
                .context_as(CliError::CLI_006, "Could not generate completions")?;
            write_result(format_args!("{}", script.trim_end()))
                .context("Could not generate completions")?;
        }
    }
    Ok(())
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
    shared_config()?.write().diagnose_as(CliError::CLI_005)
}

/// Propagate stream failures even when a downstream consumer closes early.
///
/// # Errors
/// Returns a `CLI-002` diagnosis on a failed write, possibly after partial output.
pub fn write_result(result: std::fmt::Arguments<'_>) -> Result<()> {
    writeln!(io::stdout().lock(), "{result}")
        .context_by(CliError::output, "Could not write the result")
}

fn shared_config() -> Result<&'static std::sync::RwLock<config::DocxiomConfig>> {
    config::DocxiomConfig::instance().map_err(Diagnose::diagnose)
}

/// Print registered roots, highlighting the knowledge repository.
fn list_repositories() -> Result<()> {
    let config = shared_config()?.read().diagnose_as(CliError::CLI_005)?;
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
        AgentCommands::Show => show_agent().context("Could not show agent settings"),
        AgentCommands::Script { path } => {
            save_option("script", path.as_os_str()).context("Could not select the agent script")
        }
        AgentCommands::Instructions(args) => save_option("instructions", args.path.as_os_str())
            .context("Could not select agent instructions"),
        AgentCommands::Timeout { seconds } => {
            save_option("timeout", OsStr::new(&seconds.to_string()))
                .context("Could not set the agent timeout")
        }
    }
}

fn show_agent() -> Result<()> {
    let settings = shared_config()?
        .read()
        .diagnose_as(CliError::CLI_005)?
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

fn save_option(option: &str, value: &OsStr) -> Result<()> {
    config_writer()?
        .set_agent_option(option, value)
        .diagnose()?;
    info!("Agent settings saved.");
    Ok(())
}
