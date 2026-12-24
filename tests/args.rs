//! Validate the Clap schema independently of command execution.
use clap::{CommandFactory, Parser};
use docxiom::cli::{AgentCommands, Cli, Commands};

#[test]
fn scan_accepts_a_revision_with_one_output_mode() {
    Cli::command().debug_assert();
    for mode in ["--pretty", "--toon", "--agent"] {
        assert!(Cli::try_parse_from(["DocXiom", "scan", mode, "--since", "HEAD~2"]).is_ok());
    }
    assert!(Cli::try_parse_from(["DocXiom", "scan", "--agent", "--toon"]).is_err());
}

#[test]
fn agent_timeout_fits_the_configuration_format() {
    for value in ["0", "-1", "9223372036854775808"] {
        assert!(Cli::try_parse_from(["DocXiom", "agent", "timeout", value]).is_err());
    }
    let cli = Cli::try_parse_from(["DocXiom", "agent", "timeout", "300"]).unwrap();
    assert!(matches!(
        cli.command,
        Some(Commands::Agent(AgentCommands::Timeout { seconds: 300 }))
    ));
}

#[test]
fn run_waits_at_least_one_minute() {
    for (arguments, expected) in [(vec![], 30), (vec!["--every", "5"], 5)] {
        let cli = Cli::try_parse_from(["DocXiom", "run"].into_iter().chain(arguments)).unwrap();
        assert!(matches!(cli.command, Some(Commands::Run { every }) if every == expected));
    }
    for value in ["0", "-1", "often"] {
        assert!(Cli::try_parse_from(["DocXiom", "run", "--every", value]).is_err());
    }
}
