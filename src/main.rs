//! Initialize tracing and translate parser and command outcomes into exit codes.

use clap::{CommandFactory, Parser, error::ErrorKind};
use docxiom::cli::{self, args::Cli, console};
use errxiom::Diagnose;
use std::{env, io, process::ExitCode};

fn main() -> ExitCode {
    // Keep diagnostics on stderr so command results remain usable on stdout.
    tracing_subscriber::fmt()
        .with_writer(io::stderr)
        .with_max_level(tracing::Level::INFO)
        .with_target(false)
        .with_ansi(console::color_enabled(&io::stderr()))
        .without_time()
        .init();

    let args: Vec<_> = env::args_os().collect();
    let mut verbose = args
        .iter()
        .skip(1)
        .take_while(|a| *a != "--")
        .any(|a| a == "-v" || a == "--verbose");
    let mut action = "Could not display command help";
    let result = match Cli::try_parse_from(&args) {
        Ok(parsed) => {
            verbose = parsed.verbose;
            action = parsed.failure_action();
            cli::execute(parsed)
        }
        Err(e) if matches!(e.kind(), ErrorKind::DisplayHelp | ErrorKind::DisplayVersion) => {
            cli::write_result(format_args!("{}", e.to_string().trim_end()))
        }
        Err(e) => {
            let mut words = args
                .iter()
                .skip(1)
                .filter(|a| *a != "-v" && *a != "--verbose");
            let first = words.next().and_then(|a| a.to_str());
            let unknown = first.is_none_or(|name| {
                name != "help"
                    && !Cli::command()
                        .get_subcommands()
                        .any(|cmd| cmd.get_name() == name)
            });
            let timeout = words.next().is_some_and(|a| a == "timeout");
            let mut report = cli::args::arguments(e.kind(), unknown, first, timeout);
            if unknown && cli::help().is_err() {
                report = report.solution(
                    "Help output was incomplete. Check the output destination and run DocXiom --help.",
                );
            }
            console::emit(report, verbose);
            return ExitCode::from(if unknown { 2 } else { 1 });
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            console::emit(e.diagnose().failure(action), verbose);
            ExitCode::FAILURE
        }
    }
}
