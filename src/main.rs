//! Console entry point: parse commands and delegate persistence to config.
//!
//! Diagnostics use tracing on stderr; help and lists use stdout. Failed
//! operations exit with code 1 and unknown top-level commands with code 2.
mod console;
mod scan;

use docxiom::config;
use std::{
    env,
    ffi::OsString,
    io::{self, Write},
    path::Path,
    process::ExitCode,
};
use tracing::{error, info};

fn main() -> ExitCode {
    // Keep diagnostics on stderr so command results remain usable on stdout.
    tracing_subscriber::fmt()
        .with_writer(io::stderr)
        .with_max_level(tracing::Level::INFO)
        .with_target(false)
        .with_ansi(console::color_enabled(&io::stderr()))
        .without_time()
        .init();

    match dispatch() {
        Ok(code) => code,
        Err(error) => {
            error!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// Keep native path arguments intact. Only command names and revisions require UTF-8.
fn dispatch() -> io::Result<ExitCode> {
    let mut args = env::args_os().skip(1);
    let command = args.next().unwrap_or_else(|| "help".into());
    match command.to_str() {
        Some("--help" | "-h" | "help") => print_help()?,
        Some("scan") => {
            let context = scan::scan(&args.collect::<Vec<_>>())
                .map_err(|e| io::Error::new(e.kind(), format!("scan failed: {e}")))?;
            write_result(format_args!("{context}"))?;
        }
        Some("integrate") => scan::integrate(),
        Some("run") => scan::run(),
        Some("list") => list_repositories()?,
        Some("agent") => configure_agent(&args.collect::<Vec<_>>())?,
        Some("instructions") => {
            configure_agent(&std::iter::once(command).chain(args).collect::<Vec<_>>())?
        }
        Some(action @ ("add" | "set")) => change_config(action, args.collect())?,
        other => {
            match other {
                Some(name) => error!("unknown command '{name}'"),
                None => error!("unknown command: command names must be UTF-8"),
            }
            print_help()?;
            return Ok(ExitCode::from(2));
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// Propagate stream failures even when a downstream consumer closes early.
fn write_result(result: std::fmt::Arguments<'_>) -> io::Result<()> {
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
fn configure_agent(args: &[OsString]) -> io::Result<()> {
    match args {
        [show] if show == "show" => {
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
        [option, value] => {
            let mut config = shared_config()?
                .write()
                .map_err(|_| io::Error::other("configuration write lock poisoned"))?;
            config.set_agent_option(option.to_str().unwrap_or_default(), value)?;
            info!("Agent settings saved.");
            Ok(())
        }
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "usage: agent show | agent script <PATH> | agent instructions <PATH|default> | agent timeout <SECONDS>",
        )),
    }
}

/// Hold the write lock throughout validation, mutation, and persistence.
fn change_config(action: &str, args: Vec<OsString>) -> io::Result<()> {
    let [path] = args.as_slice() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "usage: add <PATH> | set <PATH>",
        ));
    };
    let mut config = shared_config()?
        .write()
        .map_err(|_| io::Error::other("configuration write lock poisoned"))?;
    if action == "add" {
        config.add_repository(Path::new(path))?;
        info!("Repository added.");
    } else if config.set_database(Path::new(path))? {
        info!("Knowledge database set.");
    }
    Ok(())
}

/// Print supported commands without loading or creating configuration.
fn print_help() -> io::Result<()> {
    write_result(format_args!("{}", console::help()))
}
