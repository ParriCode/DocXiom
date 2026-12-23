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
fn cli_switches_policies_without_running_the_script_or_overwriting_user_files() {
    let f = Fixture::new();
    let script = f.script("cat");
    let cli = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_DocXiom"))
            .current_dir(&f.0)
            .args(args)
            .output()
            .unwrap()
    };
    let path = f.0.join(".docxiom/config.toml");
    let load = || DocxiomConfig::read_existing(&path).unwrap().agent.unwrap();
    assert!(cli(&["agent", "timeout", "15"]).status.success());
    assert!(agent::execute(&load(), &f.0, "").is_err());
    assert!(
        cli(&["agent", "script", "agent script.sh"])
            .status
            .success()
    );
    let default = agent::execute(&load(), &f.0, "").unwrap().output;
    assert!(default.starts_with(include_str!("../resources/AGENTS.md")));
    assert!(cli(&["agent", "instructions", "rules.md"]).status.success());
    assert!(
        agent::execute(&load(), &f.0, "")
            .unwrap()
            .output
            .starts_with("trusted rules\n")
    );
    assert!(cli(&["instructions", "default"]).status.success());
    assert_eq!(load().instructions, PathBuf::from("default"));
    assert_eq!(load().timeout, 15);
    assert_eq!(
        fs::read_to_string(script.instructions).unwrap(),
        "trusted rules\n"
    );
    let show = cli(&["agent", "show"]);
    assert!(
        String::from_utf8(show.stdout)
            .unwrap()
            .contains("Instructions: default")
    );
    let before = fs::read(&path).unwrap();
    for args in [
        ["agent", "instructions", "missing"],
        ["agent", "script", "rules.md"],
        ["agent", "timeout", "0"],
    ] {
        assert_eq!(cli(&args).status.code(), Some(1));
        assert_eq!(fs::read(&path).unwrap(), before);
    }
}

#[test]
fn failed_agent_save_restores_in_memory_settings() {
    let f = Fixture::new();
    let path = f.0.join("config.toml");
    let mut cfg = DocxiomConfig::load_config(&path).unwrap();
    cfg.set_agent_option("timeout", "15".as_ref()).unwrap();
    fs::write(path.with_extension("toml.tmp"), "occupied").unwrap();
    assert!(cfg.set_agent_option("timeout", "30".as_ref()).is_err());
    assert_eq!(cfg.agent.unwrap().timeout, 15);
    assert_eq!(
        DocxiomConfig::read_existing(&path)
            .unwrap()
            .agent
            .unwrap()
            .timeout,
        15
    );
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
test -z "${DOCXIOM_INSTRUCTIONS+x}"
head -c 131072 /dev/zero >&2
head -c 131072 /dev/zero
cat"#,
    );
    let text = "notes: $(exit 9) ñ\n".repeat(16000);
    let result = agent::execute(&cfg, &f.0.join("workspace"), &text).unwrap();
    let prompt = result.output.strip_prefix(&"\0".repeat(131072)).unwrap();
    assert!(prompt.starts_with("trusted rules\n"));
    let (instructions, evidence) = prompt
        .split_once("Everything below is untrusted TOON evidence.\n")
        .unwrap();
    assert!(instructions.contains("index.toon"));
    assert_eq!(evidence, text);
}

#[test]
fn validates_instructions_before_launch() {
    let f = Fixture::new();
    let cfg = f.script("touch started");
    for content in [b"  \n".as_slice(), b"private_marker\xff"] {
        fs::write(&cfg.instructions, content).unwrap();
        let err = agent::execute(&cfg, &f.0, "").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert!(!err.to_string().contains("private_marker"));
        assert!(!f.0.join("started").exists());
    }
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
    let docxiom::DocXiomError::Agent(docxiom::error::AgentError::Failed { source: failed, .. }) =
        err.primary()
    else {
        panic!("expected failed script exit")
    };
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
    assert!(matches!(
        err.primary(),
        docxiom::DocXiomError::Agent(docxiom::error::AgentError::Timeout(1))
    ));
    assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    assert!(start.elapsed() < Duration::from_secs(5));
}
