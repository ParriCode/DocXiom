//! Console entry point: parse commands and delegate persistence to config.
//!
//! Diagnostics use tracing on stderr; help and lists use stdout. Failed
//! operations exit with code 1 and unknown top-level commands with code 2.
mod git;
mod scan;

use docxiom::config;
use std::{env, io};
use tracing::{error, info, warn};

fn main() {
    // Keep diagnostics on stderr so command results remain usable on stdout.
    tracing_subscriber::fmt()
        .with_writer(io::stderr)
        .with_max_level(tracing::Level::INFO)
        .with_target(false)
        .without_time()
        .init();

    let argument = env::args().nth(1);

    match argument.as_deref() {
        None | Some("--help") | Some("-h") | Some("help") => print_help(),
        Some("scan") => scan::scan(),
        Some("integrate") => scan::integrate(),
        Some("run") => scan::run(),
        Some("list") => list_repositories(),
        Some("add") | Some("set") => {
            if let Err(error) = change_config() {
                error!("{error}");
                std::process::exit(1);
            }
        }
        Some(command) => {
            warn!("unknown command '{command}'");
            print_help();
            std::process::exit(2);
        }
    }
}

/// Load shared state and print it while holding a read lock.
fn list_repositories() {
    match config::DocxiomConfig::instance() {
        Ok(shared) => {
            let config = match shared.read() {
                Ok(config) => config,
                Err(error) => {
                    error!("configuration lock failed: {error}");
                    std::process::exit(1);
                }
            };
            print_repositories(&config);
        }
        Err(error) => {
            error!("could not load .docxiom/config.toml: {error}");
            std::process::exit(1);
        }
    }
}

/// Print registered roots, highlighting the knowledge repository.
fn print_repositories(config: &config::DocxiomConfig) {
    if let Some(path) = &config.git_knowledge_database {
        println!("- [knowledge base]: {}", path.display());
    }
    match config {
        config if config.git_repositories.is_empty() => {
            if config.git_knowledge_database.is_none() {
                println!("No repositories configured.");
            }
        }
        config => {
            for repository in &config.git_repositories {
                let marker = if repository.knowledge_base {
                    " [knowledge base]"
                } else {
                    ""
                };
                println!(
                    "- {}{}: {}",
                    repository.name,
                    marker,
                    repository.path.display()
                );
            }
        }
    }
}

/// Hold the write lock throughout validation, mutation, and persistence.
///
/// # Errors
///
/// Returns invalid-argument, initialization, poisoned-lock, or operation errors.
fn change_config() -> io::Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() != 2 || !matches!(args[0].to_str(), Some("add") | Some("set")) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "usage: add <PATH> | set <PATH>",
        ));
    }
    let shared =
        config::DocxiomConfig::instance().map_err(|error| io::Error::other(error.to_string()))?;
    let mut config = shared
        .write()
        .map_err(|error| io::Error::other(error.to_string()))?;
    if args[0] == "add" {
        config.add_repository(std::path::Path::new(&args[1]))?;
        info!("Repository added.");
    } else {
        if config.set_database(std::path::Path::new(&args[1]))? {
            info!("Knowledge database set.");
        }
    }
    Ok(())
}

/// Print supported commands without loading or creating configuration.
fn print_help() {
    println!(
        "DocXiom\n\n\
        Usage:\n  DocXiom <COMMAND>\n\n\
        Commands:\n\
          add <PATH> Register a Git repository\n\
          set <PATH> Set the knowledge repository\n\
          list       List configured repositories\n\
          help       Show this help message\n\n\
        Options:\n\
          -h, --help Show this help message\n\n\
        Planned commands (warning only):\n\
          scan       Report documentation discrepancies (read-only)\n\
          integrate  Scan, update documentation, rescan, then merge if resolved\n\
          run        Repeat integrate at a configurable interval"
    );
}
