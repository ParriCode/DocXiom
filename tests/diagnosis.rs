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
    let e = DocXiomError::Secondary {
        context: "private_marker",
        source: Box::new(AgentError::Timeout(12).into()),
        cleanup: Box::new(DocXiomError::Operation {
            operation: Operation::Cleanup,
            source: std::io::ErrorKind::PermissionDenied.into(),
        }),
    };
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
    let denied = DocXiomError::Operation {
        operation: Operation::Directory("private_marker".into()),
        source: std::io::ErrorKind::PermissionDenied.into(),
    };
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
    assert!(base.details.as_deref().unwrap().contains("42s"));
    let wrapped = DocXiomError::Context {
        source: Box::new(err.into()),
        context: "private_marker".into(),
    };
    let report = wrapped.diagnose().failure("Could not review the scan");
    assert_eq!(report.reason, base.reason);
    assert_eq!(report.solution, base.solution);
    assert_eq!(report.details, base.details);
    assert!(!report.to_string().contains("agent::execute"));
    assert!(!format!("{report:?}").contains("private_marker"));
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
        let err = DocXiomError::Agent(AgentError::Failed(failure));
        let report = err.diagnose().failure("Could not review the scan");
        assert_eq!(report.code.to_string(), "AGENT-001");
        assert!(report.solution.as_deref().unwrap().contains(hint));
        assert!(
            report
                .details
                .as_deref()
                .unwrap()
                .contains(&code.to_string())
        );
        assert!(!report.details.as_deref().unwrap().contains(hint));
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
    assert_eq!(error.details(), report.details);
    assert!(report.failure.is_none());
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
}
