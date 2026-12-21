//! Exercise the real process protocol with local scripts in disposable directories.
#![cfg(unix)]
use docxiom::{
    agent::{self, AgentConfig},
    config::DocxiomConfig,
};
use std::{
    fs, io,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "docxiom agent {} {}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("workspace")).unwrap();
        Self(root)
    }

    fn script(&self, body: &str) -> AgentConfig {
        let script = self.0.join("agent script.sh");
        let instructions = self.0.join("rules.md");
        fs::write(&instructions, "trusted rules\n").unwrap();
        fs::write(&script, format!("#!/bin/sh\nset -eu\n{body}\n")).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
        AgentConfig {
            script,
            instructions,
            timeout: 5,
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn settings_are_optional_and_survive_save() {
    let f = Fixture::new();
    let path = f.0.join("config.toml");
    assert!(DocxiomConfig::load_config(&path).unwrap().agent.is_none());
    let section = "[agent]\nscript='./.docxiom/agent.sh'\ninstructions='./.docxiom/AGENTS.md'\n";
    fs::write(&path, section).unwrap();
    DocxiomConfig::read_existing(&path).unwrap().save().unwrap();
    let settings = DocxiomConfig::read_existing(&path).unwrap().agent.unwrap();
    assert_eq!(settings.timeout, 300);
    assert_eq!(settings.script, PathBuf::from("./.docxiom/agent.sh"));
    fs::write(&path, format!("{section}timeout=0")).unwrap();
    assert_eq!(
        DocxiomConfig::read_existing(&path).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}

#[test]
fn delivers_exact_input_and_separate_instructions_without_pipe_deadlock() {
    let f = Fixture::new();
    let cfg = f.script(
        r#"test "$PWD" = "$DOCXIOM_WORKSPACE"
cat "$DOCXIOM_INSTRUCTIONS"
head -c 131072 /dev/zero >&2
head -c 131072 /dev/zero
cat"#,
    );
    let text = "notes: $(exit 9) ñ\n".repeat(16000);
    let result = agent::execute(&cfg, &f.0.join("workspace"), &text).unwrap();
    assert_eq!(
        result.output,
        format!("trusted rules\n{}{text}", "\0".repeat(131072))
    );
}

#[test]
fn validates_instructions_before_launch() {
    let f = Fixture::new();
    let cfg = f.script("touch started");
    fs::remove_file(&cfg.instructions).unwrap();
    let err = agent::execute(&cfg, &f.0, "").unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::NotFound);
    assert!(!f.0.join("started").exists());
}

#[test]
fn rejects_failed_and_malformed_output() {
    let f = Fixture::new();
    let err = agent::execute(&f.script("echo private_marker >&2; exit 7"), &f.0, "").unwrap_err();
    assert!(err.to_string().contains('7') && !err.to_string().contains("private_marker"));
    let failed = err
        .get_ref()
        .unwrap()
        .downcast_ref::<agent::AgentFailure>()
        .unwrap();
    assert_eq!(failed.status.code(), Some(7));
    assert_eq!(failed.stderr, b"private_marker\n");
    assert!(!format!("{err:?}").contains("private_marker"));
    for body in ["printf '\\377'", "head -c 4194305 /dev/zero"] {
        let err = agent::execute(&f.script(body), &f.0, "").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }
}

#[test]
fn deadline_covers_blocked_input_and_child_processes() {
    let f = Fixture::new();
    let mut cfg = f.script("sleep 10 & wait");
    cfg.timeout = 1;
    let start = Instant::now();
    let err = agent::execute(&cfg, &f.0, &"x".repeat(1024 * 1024)).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    assert!(start.elapsed() < Duration::from_secs(5));
}
