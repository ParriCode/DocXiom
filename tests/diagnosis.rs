//! Exercise the real CLI in disposable directories and check the disclosure boundary.
#![cfg(unix)]
use docxiom::{
    Diagnose, DocXiomError,
    error::{AgentError, Operation},
};
use std::{fs, path::Path, process::Command};

fn failure(dir: &Path, args: &[&str], no_git: bool) -> String {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_DocXiom"));
    cmd.current_dir(dir).args(args);
    if no_git {
        cmd.env("PATH", dir);
    }
    let out = cmd.output().unwrap();
    let log = String::from_utf8(out.stderr).unwrap();
    assert_eq!(out.status.code(), Some(1), "{log}");
    assert!(out.stdout.is_empty());
    assert_eq!(log.matches("ERROR [").count(), 1, "{log}");
    let (_, body) = log.split_once("\n\n  Reason\n    ").unwrap();
    let (why, fix) = body.split_once("\n\n  Solution\n    ").unwrap();
    assert!(!why.trim().is_empty() && !fix.trim().is_empty());
    assert!(!log.contains("private_marker") && !log.contains(dir.to_str().unwrap()));
    log
}

#[test]
fn same_os_error_different_actions_and_recovery() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let plain = failure(dir, &["add", "private_marker"], false);
    assert!(plain.starts_with("ERROR [IO-001] Could not add repository"));
    assert!(plain.contains("directory does not exist") && !plain.contains("Git"));
    assert!(!plain.contains("Technical details"));
    for args in [
        ["-v", "add", "private_marker"],
        ["add", "private_marker", "--verbose"],
    ] {
        let verbose = failure(dir, &args, false);
        assert!(verbose.starts_with(&format!("{plain}\n  Technical details")));
        assert!(verbose.contains("canonicalize") && verbose.contains("NotFound"));
        assert!(
            !verbose.contains("CliError") && !verbose.contains("cannot resolve repository path")
        );
    }
    let missing_git = failure(dir, &["set", ".", "-v"], true);
    assert!(missing_git.contains("[IO-002] Could not select the knowledge base"));
    assert!(missing_git.contains("PATH") && missing_git.contains("NotFound"));
    assert!(!missing_git.contains("directory does not exist"));
    let invalid = failure(dir, &["add", "."], false);
    assert!(invalid.contains("[GIT-001]") && invalid.contains("version-controlled"));
    assert!(!invalid.contains("rev-parse"));
}

#[test]
fn settings_and_parser_failures_do_not_reveal_input() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let missing = failure(dir, &["scan"], false);
    assert!(missing.contains("IO-003") && missing.contains("DocXiom set"));
    assert!(!dir.join(".docxiom").exists());
    let args = failure(dir, &["agent", "timeout", "private_marker", "-v"], false);
    assert!(args.contains("positive whole number") && args.contains("Clap"));
    let conflict = failure(dir, &["scan", "--pretty", "--toon"], false);
    assert!(conflict.contains("only one") && !conflict.contains("Technical details"));
    fs::create_dir(dir.join(".docxiom")).unwrap();
    fs::write(dir.join(".docxiom/config.toml"), "bad = private_marker").unwrap();
    for command in ["list", "scan"] {
        let log = failure(dir, &[command, "--verbose"], false);
        assert!(log.contains("CFG-001") && log.contains("line 1") && log.contains("parse_config"));
    }
}

#[test]
fn secondary_failure_keeps_code_and_blocks_blind_retry() {
    let e = docxiom::error::with_secondary(
        AgentError::Timeout(12).into(),
        "private_marker",
        Operation::Cleanup.failed(std::io::ErrorKind::PermissionDenied.into()),
    );
    assert_eq!(
        e.cleanup().unwrap().kind(),
        std::io::ErrorKind::PermissionDenied
    );
    assert_eq!(e.primary().kind(), std::io::ErrorKind::TimedOut);
    let report = e.diagnose().failure("Could not review the scan");
    let plain = report.to_string();
    assert!(
        plain.contains("AGENT-002") && plain.contains("12 second") && plain.contains("uncertain")
    );
    assert!(!plain.contains("PermissionDenied"));
    let full = format!("{report:#}");
    assert!(full.contains("PermissionDenied") && !full.contains("private_marker"));
}

#[test]
fn existing_file_and_denied_access_have_distinct_guidance() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("private_marker"), "").unwrap();
    let log = failure(dir.path(), &["add", "private_marker", "-v"], false);
    assert!(log.contains("NotADirectory") && log.contains("Choose a directory"));
    let denied = Operation::Directory("private_marker".into())
        .failed(std::io::ErrorKind::PermissionDenied.into());
    let report = denied.diagnose().failure("Could not add repository");
    assert!(report.to_string().contains("permissions"));
    assert!(!format!("{report:#}").contains("private_marker"));
}

#[test]
fn verbose_success_preserves_machine_output() {
    let dir = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_DocXiom"))
            .current_dir(dir.path())
            .args(args)
            .output()
            .unwrap()
    };
    let plain = run(&["list"]);
    let verbose = run(&["--verbose", "list"]);
    assert!(plain.status.success() && verbose.status.success());
    assert_eq!(plain.stdout, verbose.stdout);
    assert!(verbose.stderr.is_empty());
}

#[test]
fn command_context_keeps_derived_guidance_and_details() {
    let err = AgentError::Timeout(42);
    let base = err.diagnose();
    assert_eq!(base.code.to_string(), "AGENT-002");
    assert!(base.reason.as_deref().unwrap().contains("42"));
    assert!(base.detail_text().unwrap().contains("42s"));
    let report = DocXiomError::from(err)
        .diagnose()
        .failure("Could not review the scan");
    assert_eq!(report.reason, base.reason);
    assert_eq!(report.solution, base.solution);
    assert_eq!(report.detail_text(), base.detail_text());
    assert!(!report.to_string().contains("agent::execute"));
}

#[test]
fn only_status_crosses_the_agent_boundary() {
    use docxiom::error::AgentFailure;
    use std::{os::unix::process::ExitStatusExt, process::ExitStatus};
    for (code, hint) in [(126, "permissions"), (127, "PATH"), (7, "configuration")] {
        let failure = AgentFailure {
            status: ExitStatus::from_raw(code << 8),
            stderr: b"private_marker".to_vec(),
            truncated: false,
        };
        let err = DocXiomError::Agent(AgentError::from(failure));
        let report = err.diagnose().failure("Could not review the scan");
        assert_eq!(report.code.to_string(), "AGENT-001");
        assert!(report.solution.as_deref().unwrap().contains(hint));
        assert!(report.detail_text().unwrap().contains(&code.to_string()));
        assert!(!report.detail_text().unwrap().contains(hint));
        assert!(!format!("{report:?}").contains("private_marker"));
    }
}

#[test]
fn question_mark_preserves_source_and_delegates_errxiom_fields() {
    fn review() -> docxiom::Result<()> {
        Err(AgentError::Timeout(15))?;
        Ok(())
    }

    let error = review().unwrap_err();
    let source = std::error::Error::source(&error).unwrap();
    assert!(matches!(
        source.downcast_ref::<AgentError>(),
        Some(AgentError::Timeout(15))
    ));
    let report = error.diagnose();
    assert_eq!(error.code().to_string(), "AGENT-002");
    assert_eq!(error.reason(), report.reason);
    assert_eq!(error.solution(), report.solution);
    assert_eq!(error.details().as_deref(), report.detail_text());
    assert!(report.failure.is_none());
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
}

#[test]
fn command_conversion_forwards_the_entire_domain_report() {
    use docxiom::{cli::CommandResult, error::CliError};
    use std::error::Error;

    fn dispatch(result: docxiom::Result<()>) -> CommandResult<()> {
        result?;
        Ok(())
    }

    let domain = docxiom::error::with_secondary(
        AgentError::Timeout(9).into(),
        "private_marker",
        std::io::Error::from(std::io::ErrorKind::PermissionDenied),
    );
    let expected = domain.diagnose();
    let command = dispatch(Err(domain)).unwrap_err();
    assert!(matches!(command, CliError::Library(_)));
    assert!(command.source().unwrap().is::<DocXiomError>());
    let report = command.diagnose();
    assert_eq!(report.code.to_string(), "AGENT-002");
    assert_eq!(format!("{report:#}"), format!("{expected:#}"));
    assert!(!format!("{report:#}").contains("private_marker"));
    assert!(
        report
            .error_label_visible(false)
            .to_string()
            .starts_with("[AGENT-002]")
    );
}

#[test]
fn local_argument_errors_keep_the_cli_category() {
    let dir = tempfile::tempdir().unwrap();
    let log = failure(dir.path(), &["-v", "agent", "timeout", "0"], false);
    assert!(log.starts_with("ERROR [CLI-001]"));
    assert_eq!(log.matches("ERROR").count(), 1);
    assert!(log.contains("Technical details"));
}

#[test]
fn transparent_layers_preserve_domain_guidance_and_local_io_fallback() {
    use docxiom::error::{AnalysisError, CliError};

    let domain = AnalysisError::MissingSources;
    let expected = domain.diagnose();
    let command = CliError::from(DocXiomError::from(domain));
    assert_eq!(command.code().to_string(), expected.code.to_string());
    assert_eq!(command.reason(), expected.reason);
    assert_eq!(command.solution(), expected.solution);
    assert_eq!(command.details().as_deref(), expected.detail_text());
    assert_eq!(format!("{:#}", command.diagnose()), format!("{expected:#}"));

    let io = DocXiomError::from(std::io::Error::other("private_marker"));
    assert_eq!(io.code().to_string(), "CLI-004");
    assert!(!format!("{:#}", io.diagnose()).contains("private_marker"));
}

#[test]
fn nested_context_preserves_os_cause_and_cleanup_without_leaking_stage_labels() {
    use docxiom::error::{CliError, with_secondary};
    use std::{error::Error, io};

    let original = io::Error::from_raw_os_error(2);
    let primary = Operation::Directory("private_marker".into()).failed(original);
    let error = with_secondary(
        primary,
        "private_marker",
        io::Error::from(io::ErrorKind::PermissionDenied),
    );
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    assert_eq!(
        error.cleanup().unwrap().kind(),
        io::ErrorKind::PermissionDenied
    );
    let command = CliError::from(error);
    let mut cause: &dyn Error = &command;
    while let Some(source) = cause.source() {
        cause = source;
    }
    assert_eq!(
        cause.downcast_ref::<io::Error>().unwrap().raw_os_error(),
        Some(2)
    );

    let report = command.diagnose();
    assert_eq!(report.code.to_string(), "IO-001");
    let plain = report.to_string();
    assert!(plain.contains("directory does not exist") && plain.contains("uncertain"));
    assert!(plain.contains("before retrying") && !plain.contains("OS code"));
    let verbose = format!("{report:#}");
    assert!(verbose.contains("OS code 2") && verbose.contains("PermissionDenied"));
    assert!(!verbose.contains("private_marker"));
}

#[test]
fn operation_advice_keeps_defaults_when_only_the_reason_changes() {
    use std::io::ErrorKind::*;
    for (operation, kind, fragment) in [
        (Operation::AgentFile, NotFound, "does not exist"),
        (Operation::Script, NotFound, "interpreter"),
        (Operation::Transport, PermissionDenied, "denied"),
        (Operation::Cleanup, PermissionDenied, "may remain"),
    ] {
        let expected = operation.solution();
        let error = operation.failed(kind.into());
        let report = error.diagnose();
        assert_eq!(report.solution, expected);
        assert!(report.reason.unwrap().contains(fragment));
    }
}

#[test]
fn invalid_utf8_settings_are_never_reinitialized() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(".docxiom/config.toml");
    fs::create_dir(dir.path().join(".docxiom")).unwrap();
    let contents = b"private_marker\xff";
    fs::write(&path, contents).unwrap();
    for command in ["scan", "list"] {
        let log = failure(dir.path(), &[command, "-v"], false);
        assert!(log.contains("[IO-003]") && log.contains("Save .docxiom/config.toml as UTF-8"));
        assert!(log.contains("InvalidData"));
        assert_eq!(fs::read(&path).unwrap(), contents);
    }
}

#[test]
fn command_result_retains_catalog_guidance_until_rendering() {
    use docxiom::{cli::CommandResult, error::CliError};
    use errxiom::ResultExt;

    let result: CommandResult<()> = Err(CliError::CLI_006);
    let report = result
        .diagnose()
        .context("Could not add repository")
        .unwrap_err();
    assert_eq!(report.code.to_string(), "CLI-006");
    assert_eq!(report.failure.as_deref(), Some("Could not add repository"));
    assert_eq!(report.reason, CliError::Completion.reason());
    assert_eq!(report.solution, CliError::Completion.solution());
    assert!(report.captured_source().is_some());
    let verbose = report.verbose(true).source_visible(false).to_string();
    assert!(verbose.contains("completion generation"));
    assert!(!verbose.contains("invalid completion encoding"));
}

#[test]
fn command_selector_distinguishes_pipe_failure_and_preserves_other_causes() {
    use docxiom::error::CliError;
    use errxiom::ResultExt;
    use std::io::ErrorKind;
    for (kind, advice) in [
        (ErrorKind::BrokenPipe, "redirect the result"),
        (ErrorKind::PermissionDenied, "Check that the destination"),
    ] {
        let result: std::io::Result<()> = Err(kind.into());
        let report = result
            .context_by(CliError::output, "Could not list repositories")
            .unwrap_err();
        assert_eq!(report.code.to_string(), "CLI-002");
        assert_eq!(
            report.failure.as_deref(),
            Some("Could not list repositories")
        );
        assert!(report.solution.unwrap().contains(advice));
    }
}

#[test]
fn dispatch_sets_action_even_when_initialization_fails() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join(".docxiom")).unwrap();
    fs::write(
        dir.path().join(".docxiom/config.toml"),
        "bad = private_marker",
    )
    .unwrap();
    for (command, action) in [
        ("add", "add repository"),
        ("set", "select the knowledge base"),
    ] {
        let log = failure(dir.path(), &[command, ".", "-v"], false);
        assert!(
            log.starts_with(&format!("ERROR [CFG-001] Could not {action}")),
            "{log}"
        );
    }
}

mod sandbox;

#[test]
fn rejected_json_keeps_private_output_out_of_integration_diagnostics() {
    let fixture = sandbox::agent::Fixture::named("service-port");
    let root = fixture.temp.path().join("root");
    for (body, code, hint) in [
        ("echo private_marker", "EDIT-002", "one explained decision"),
        (
            r#"decide no | jq '.changes += [{action:"create",note:"../private_marker.md",content:"x",review:false,reason:"x"}]'"#,
            "EDIT-008",
            "relative .md",
        ),
        (
            r#"decide no | jq '.changes += [{action:"create",note:"private_marker.md",content:"[[private_marker_missing]]",review:false,reason:"x"}]'"#,
            "EDIT-006",
            "incoming links",
        ),
        (
            r#"decide no | jq '.changes[0]+={action:"edit",edits:[{find:"private_marker",replace:"x"}]}'"#,
            "EDIT-004",
            "unique matches",
        ),
    ] {
        let config = fixture.config(body);
        let script = config.agent.unwrap().script;
        assert!(
            Command::new(env!("CARGO_BIN_EXE_DocXiom"))
                .current_dir(&root)
                .args(["agent", "script"])
                .arg(script)
                .output()
                .unwrap()
                .status
                .success()
        );
        let plain = failure(&root, &["integrate"], false);
        assert!(
            plain.starts_with(&format!(
                "ERROR [{code}] Could not integrate the documentation"
            )),
            "{plain}"
        );
        assert!(plain.contains(hint) && !plain.contains("Technical details"));
        for args in [["-v", "integrate"], ["integrate", "--verbose"]] {
            let verbose = failure(&root, &args, false);
            assert!(
                verbose.starts_with(&format!("{plain}\n  Technical details")),
                "{verbose}"
            );
        }
        assert!(!root.join(".docxiom/state.toml").exists());
    }
}
