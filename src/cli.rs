//! Dispatch validated Clap commands and write user-facing results.
use crate::{console, scan};
use clap::CommandFactory;
use docxiom::{
    args::{AgentCommands, Cli, Commands},
    config,
};
use std::{
    ffi::OsStr,
    io::{self, Write},
    sync::RwLockWriteGuard,
};
use tracing::info;

/// Dispatch exactly one command per invocation.
pub(super) fn execute(cli: Cli) -> io::Result<()> {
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
            let context = scan::scan(args)
                .map_err(|e| io::Error::new(e.kind(), format!("scan failed: {e}")))?;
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
            let script = String::from_utf8(output)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            write_result(format_args!("{}", script.trim_end()))
        }
    }
}

pub(super) fn help() -> io::Result<()> {
    let help = Cli::command().render_help();
    write_result(format_args!("{}", help.to_string().trim_end()))
}

fn config_writer() -> io::Result<RwLockWriteGuard<'static, config::DocxiomConfig>> {
    shared_config()?
        .write()
        .map_err(|_| io::Error::other("configuration write lock poisoned"))
}

/// Propagate stream failures even when a downstream consumer closes early.
pub(super) fn write_result(result: std::fmt::Arguments<'_>) -> io::Result<()> {
    writeln!(io::stdout().lock(), "{result}").map_err(|e| {
        io::Error::new(
            e.kind(),
            format!("could not write to stdout: {e}. Output may be incomplete."),
        )
    })
}

fn shared_config() -> io::Result<&'static std::sync::RwLock<config::DocxiomConfig>> {
    config::DocxiomConfig::instance().map_err(|e| io::Error::new(e.kind(), e))
}

/// Print registered roots, highlighting the knowledge repository.
fn list_repositories() -> io::Result<()> {
    let config = shared_config()?
        .read()
        .map_err(|_| io::Error::other("configuration read lock poisoned"))?;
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
fn configure_agent(action: AgentCommands) -> io::Result<()> {
    match action {
        AgentCommands::Show => {
            let settings = shared_config()?
                .read()
                .map_err(|_| io::Error::other("configuration read lock poisoned"))?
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

fn save_option(option: &str, value: &OsStr) -> io::Result<()> {
    config_writer()?.set_agent_option(option, value)?;
    info!("Agent settings saved.");
    Ok(())
}
