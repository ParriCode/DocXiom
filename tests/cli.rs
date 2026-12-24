use std::process::Command;

#[cfg(unix)]
#[test]
fn clap_metadata_and_invalid_arguments_never_initialize_configuration() {
    let dir = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_DocXiom"))
            .current_dir(dir.path())
            .args(args)
            .output()
            .unwrap()
    };
    for (args, expected) in [
        (vec![], "Usage:"),
        (vec!["--version"], env!("CARGO_PKG_VERSION")),
        (vec!["help", "scan"], "--since"),
        (vec!["completions", "zsh"], "#compdef DocXiom"),
    ] {
        let out = run(&args);
        assert!(out.status.success() && out.stderr.is_empty());
        assert!(String::from_utf8_lossy(&out.stdout).contains(expected));
    }
    let invalid = run(&["set", "first", "private_marker"]);
    assert_eq!(invalid.status.code(), Some(1));
    assert!(!String::from_utf8_lossy(&invalid.stderr).contains("private_marker"));
    assert_eq!(run(&["agent", "missing"]).status.code(), Some(1));
    assert!(!dir.path().join(".docxiom").exists());
}

#[test]
fn integrations_require_existing_settings() {
    let dir = tempfile::tempdir().unwrap();
    let cli = |name: &str| {
        Command::new(env!("CARGO_BIN_EXE_DocXiom"))
            .current_dir(dir.path())
            .arg(name)
            .output()
            .unwrap()
    };
    for (name, action) in [
        ("integrate", "Could not integrate the documentation"),
        ("run", "Could not keep the documentation up to date"),
    ] {
        let out = cli(name);
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
        let log = String::from_utf8_lossy(&out.stderr);
        assert!(log.contains(&format!("[IO-003] {action}")), "{log}");
    }
    assert!(!dir.path().join(".docxiom").exists());
}

#[cfg(unix)]
#[test]
fn invalid_command_and_revision_bytes_have_distinct_exit_codes() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    for (prefix, code) in [(vec![], 2), (vec!["scan", "--since"], 1)] {
        let out = Command::new(env!("CARGO_BIN_EXE_DocXiom"))
            .args(prefix)
            .arg(OsStr::from_bytes(b"\xff"))
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(code), "{log}");
        assert!(log.contains("UTF-8") && !log.contains("panicked"));
        if code == 1 {
            assert!(out.stdout.is_empty());
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn failed_stdout_write_is_reported_once() {
    let out = Command::new(env!("CARGO_BIN_EXE_DocXiom"))
        .arg("help")
        .stdout(std::fs::File::create("/dev/full").unwrap())
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{log}");
    assert_eq!(log.matches("Output may be incomplete").count(), 1);
    assert!(log.contains("[CLI-002] Could not display command help"));
    assert!(log.contains("destination is full") && log.contains("Free space"));
    assert!(!log.contains("panicked"));
}

#[test]
fn unknown_command_returns_usage_and_code_two() {
    let out = Command::new(env!("CARGO_BIN_EXE_DocXiom"))
        .arg("unknown")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stdout).contains("Usage:"));
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown command"));
}
