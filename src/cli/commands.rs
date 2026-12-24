//! Dispatch validated Clap commands and write user-facing results.
use super::{AgentCommands, Cli, Commands, ScanArgs, StateCommands, console};
use crate::{
    analysis,
    config::{AgentOption, CONFIG_PATH, DocxiomConfig},
    error::CliError,
    state::State,
    workflow,
};
use clap::CommandFactory;
use errxiom::{Result, ResultExt};
use std::{
    io::{self, Write},
    path::Path,
    sync::mpsc,
    time::Duration,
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
            config()
                .and_then(|mut config| config.add_repository(path).diagnose())
                .context("Could not add repository")?;
            info!("Repository added.");
        }
        Commands::Set { path } => {
            if config()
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
            scan(args).context(action)?;
        }
        Commands::Agent(action) => configure_agent(action)?,
        Commands::State(StateCommands::Show) => {
            show_state().context("Could not show the saved progress")?
        }
        Commands::State(StateCommands::Path { path }) => {
            config()
                .and_then(|mut config| config.set_state_path(&path).diagnose())
                .context("Could not select the state file")?;
            info!("State location saved. Existing progress was not moved.");
        }
        Commands::Instructions(args) => configure_agent(AgentCommands::Instructions(args))?,
        Commands::Integrate => integrate().context("Could not integrate the documentation")?,
        Commands::Run { every } => {
            run(every).context("Could not keep the documentation up to date")?
        }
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

/// Propagate stream failures even when a downstream consumer closes early.
///
/// # Errors
/// Returns a `CLI-002` diagnosis on a failed write, possibly after partial output.
pub fn write_result(result: std::fmt::Arguments<'_>) -> Result<()> {
    writeln!(io::stdout().lock(), "{result}")
        .context_by(CliError::output, "Could not write the result")
}

/// Load settings for commands that may initialize the file.
fn config() -> Result<DocxiomConfig> {
    DocxiomConfig::load_config(CONFIG_PATH).diagnose()
}

/// Load settings for commands that must not create them.
fn existing_config() -> Result<DocxiomConfig> {
    DocxiomConfig::read_existing(Path::new(CONFIG_PATH)).diagnose()
}

/// Run one integration cycle and explain how to review it.
fn integrate() -> Result<()> {
    let config = existing_config()?;
    if console::interactive() {
        info!("Updating documentation…");
    }
    let result = workflow::integrate(&config).diagnose()?;
    write_result(format_args!("{}", console::integration(&result)))
}

/// Repeat integrations. Settings are read again so changes apply to the next cycle.
fn run(minutes: u32) -> Result<()> {
    let (sender, stop) = mpsc::channel();
    // The agent has its own process group and would survive an abrupt exit.
    ctrlc::set_handler(move || {
        info!("Stopping. A cycle in progress will finish first.");
        // The receiver only disappears when the process is already ending.
        let _ = sender.send(());
    })
    .context_as(CliError::CLI_007, "Could not prepare a safe stop")?;
    let pause = Duration::from_secs(u64::from(minutes) * 60);
    workflow::repeat(pause, &stop, || {
        integrate()?;
        info!("Next check in {minutes} min. Press Ctrl+C to stop.");
        Ok(())
    })
}

/// Print a report, TOON or an agent review. Unlike other commands, never create settings.
fn scan(args: ScanArgs) -> Result<()> {
    let config = existing_config()?;
    let since = args.since.as_deref();
    let text = if args.agent {
        if console::interactive() {
            info!("Preparing agent review…");
        }
        console::review(workflow::review(&config, since).diagnose()?.as_ref())
    } else if args.pretty || (!args.toon && console::interactive()) {
        console::report(&analysis::report(&config, since).diagnose()?)
    } else {
        analysis::scan(&config, since).diagnose()?
    };
    write_result(format_args!("{text}"))
}

/// Print registered roots, highlighting the knowledge repository.
fn list_repositories() -> Result<()> {
    let config = config()?;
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
fn configure_agent(command: AgentCommands) -> Result<()> {
    let (option, action) = match command {
        AgentCommands::Show => return show_agent().context("Could not show agent settings"),
        AgentCommands::Script { path } => (
            AgentOption::Script(path),
            "Could not select the agent script",
        ),
        AgentCommands::Instructions(args) => (
            AgentOption::Instructions(args.path),
            "Could not select agent instructions",
        ),
        AgentCommands::Model { name } => {
            (AgentOption::Model(name), "Could not select the agent model")
        }
        AgentCommands::Effort { level } => (
            AgentOption::Effort(level),
            "Could not select the agent effort",
        ),
        AgentCommands::Timeout { seconds } => (
            AgentOption::Timeout(seconds),
            "Could not set the agent timeout",
        ),
    };
    config()
        .and_then(|mut config| config.set_agent_option(option).diagnose())
        .context(action)?;
    info!("Agent settings saved.");
    Ok(())
}

/// Print saved progress without creating the state file.
fn show_state() -> Result<()> {
    let path = config()?.state_path();
    let state = State::load(&path).diagnose()?;
    if console::interactive() {
        return write_result(format_args!("{}", console::progress(&path, &state)));
    }
    write_result(format_args!("Location: {}", path.display()))?;
    if state.sources().is_empty() {
        write_result(format_args!("No processed commits recorded."))?;
    }
    for entry in state.sources() {
        write_result(format_args!(
            "- {} [{}]: {}",
            entry.repository.display(),
            entry.branch,
            entry.last_processed_commit
        ))?;
    }
    Ok(())
}

fn show_agent() -> Result<()> {
    let settings = config()?.agent.unwrap_or_default();
    let script = if settings.script.as_os_str().is_empty() {
        "not configured".to_owned()
    } else {
        settings.script.display().to_string()
    };
    let model = settings.model.as_deref().unwrap_or("provider default");
    let effort = settings.effort.as_deref().unwrap_or("provider default");
    if console::interactive() {
        return write_result(format_args!(
            "{}\n  Script         {}\n  Instructions   {}\n  Model          {model}\n  Effort         {effort}\n  Timeout        {} s",
            console::heading("Agent settings"),
            console::safe(&script),
            console::safe(&settings.instructions.display().to_string()),
            settings.timeout
        ));
    }
    write_result(format_args!(
        "Script: {script}\nInstructions: {}\nModel: {model}\nEffort: {effort}\nTimeout: {} s",
        settings.instructions.display(),
        settings.timeout
    ))
}
