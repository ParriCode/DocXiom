//! Initialize tracing and translate parser and command outcomes into exit codes.

use clap::{CommandFactory, Parser, error::ErrorKind};
use docxiom::cli::{self, args::Cli, console};
use errxiom::ResultExt;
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
    let mut exit = ExitCode::FAILURE;
    let mut verbose = args
        .iter()
        .skip(1)
        .take_while(|a| *a != "--")
        .any(|a| a == "-v" || a == "--verbose");
    let invalid_arguments = |e: &clap::Error| {
        let mut words = args
            .iter()
            .skip(1)
            .filter(|a| *a != "-v" && *a != "--verbose");
        let first = words.next().and_then(|a| a.to_str());
        let unknown = first
            .is_none_or(|name| name != "help" && Cli::command().find_subcommand(name).is_none());
        let timeout = words.next().is_some_and(|a| a == "timeout");
        let mut report = cli::args::arguments(e.kind(), unknown, first, timeout);
        if unknown {
            exit = ExitCode::from(2);
            if cli::help().is_err() {
                report = report.solution(
                    "Help output was incomplete. Check the output destination and run DocXiom --help.",
                );
            }
        }
        report
    };

    // Clap treats help and version as successful requests delivered via Err.
    let result = match Cli::try_parse_from(&args) {
        Err(e) if matches!(e.kind(), ErrorKind::DisplayHelp | ErrorKind::DisplayVersion) => {
            cli::write_result(format_args!("{}", e.to_string().trim_end()))
                .context("Could not display command help")
        }
        parsed => parsed.diagnose_by(invalid_arguments).and_then(|cli| {
            verbose = cli.verbose;
            cli::execute(cli)
        }),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(report) => {
            console::emit(report, verbose);
            exit
        }
    }
}
