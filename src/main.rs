//! Initialize tracing and translate parser and command outcomes into exit codes.
mod cli;
mod console;
mod scan;

use clap::{
    CommandFactory, Parser,
    error::{ContextKind, ErrorKind},
};
use docxiom::args::Cli;
use std::{env, io, process::ExitCode};
use tracing::error;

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

/// Preserve the CLI exit contract while letting Clap validate arguments.
fn dispatch() -> io::Result<ExitCode> {
    let args: Vec<_> = env::args_os().collect();
    match Cli::try_parse_from(&args) {
        Ok(parsed) => cli::execute(parsed)?,
        Err(e) if matches!(e.kind(), ErrorKind::DisplayHelp | ErrorKind::DisplayVersion) => {
            cli::write_result(format_args!("{}", e.to_string().trim_end()))?;
        }
        Err(e) => {
            let first = args.get(1).and_then(|arg| arg.to_str());
            let unknown = first.is_none_or(|name| {
                !Cli::command()
                    .get_subcommands()
                    .any(|cmd| cmd.get_name() == name)
                    && name != "help"
            });
            if unknown {
                if first.is_none() {
                    error!("unknown command: command names must be UTF-8");
                } else if let Some(suggestion) = e.get(ContextKind::SuggestedSubcommand) {
                    error!("unknown command. Did you mean '{suggestion}'?");
                } else {
                    error!("unknown command. Run DocXiom --help for available commands.");
                }
                cli::help()?;
                return Ok(ExitCode::from(2));
            }
            // Clap's full diagnostic may echo private path or option values.
            let mut reason = match e.kind() {
                ErrorKind::InvalidUtf8 => "expected a UTF-8 argument".to_owned(),
                _ => e.kind().to_string(),
            };
            if let Some(hint) = e
                .get(ContextKind::SuggestedArg)
                .or_else(|| e.get(ContextKind::SuggestedSubcommand))
            {
                reason.push_str(&format!(". Did you mean '{hint}'?"));
            }
            if let Some(usage) = e.get(ContextKind::Usage) {
                reason.push_str(&format!("\n{usage}"));
            }
            return Err(io::Error::new(io::ErrorKind::InvalidInput, reason));
        }
    }
    Ok(ExitCode::SUCCESS)
}
