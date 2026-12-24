//! Exercise the real process protocol with local scripts in disposable directories.
#![cfg(unix)]
use docxiom::{
    agent::{self, AgentConfig, Task},
    config::{AgentOption, DocxiomConfig},
};
use std::{
    fs, io,
    path::PathBuf,
    process::Command,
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
        let draft = self.0.join("agent script.draft");
        fs::write(&draft, format!("#!/bin/sh\nset -eu\n{body}\n")).unwrap();
        // A child forked by a parallel test inherits files open for writing here,
        // and Linux refuses to run them (ETXTBSY). Let another process write it.
        let installed = Command::new("install")
            .args(["-m", "700"])
            .args([&draft, &script])
            .status()
            .unwrap();
        assert!(installed.success());
        AgentConfig {
            script,
            instructions,
            timeout: 5,
            ..AgentConfig::default()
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
    assert!(agent::execute(&load(), Task::Review, &f.0, "").is_err());
    assert!(
        cli(&["agent", "script", "agent script.sh"])
            .status
            .success()
    );
    let default = agent::execute(&load(), Task::Review, &f.0, "")
        .unwrap()
        .output;
    assert!(default.starts_with(include_str!("../resources/AGENTS.md")));
    assert!(cli(&["agent", "instructions", "rules.md"]).status.success());
    assert!(
        agent::execute(&load(), Task::Review, &f.0, "")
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
        ["agent", "model", "--private_marker"],
        ["agent", "model", "private_marker name"],
        ["agent", "effort", "low;private_marker"],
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
    cfg.set_agent_option(AgentOption::Timeout(15)).unwrap();
    fs::write(path.with_extension("toml.tmp"), "occupied").unwrap();
    assert!(cfg.set_agent_option(AgentOption::Timeout(30)).is_err());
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
    let result = agent::execute(&cfg, Task::Review, &f.0.join("workspace"), &text).unwrap();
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
        let err = agent::execute(&cfg, Task::Review, &f.0, "").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert!(!err.to_string().contains("private_marker"));
        assert!(!f.0.join("started").exists());
    }
    fs::remove_file(&cfg.instructions).unwrap();
    let err = agent::execute(&cfg, Task::Review, &f.0, "").unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::NotFound);
    assert!(!f.0.join("started").exists());
}

#[test]
fn rejects_failed_and_malformed_output() {
    let f = Fixture::new();
    let err = agent::execute(
        &f.script("echo private_marker >&2; exit 7"),
        Task::Review,
        &f.0,
        "",
    )
    .unwrap_err();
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
        let err = agent::execute(&f.script(body), Task::Review, &f.0, "").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }
}

#[test]
fn deadline_covers_blocked_input_and_child_processes() {
    let f = Fixture::new();
    let mut cfg = f.script("sleep 10 & wait");
    cfg.timeout = 1;
    let start = Instant::now();
    let err = agent::execute(&cfg, Task::Review, &f.0, &"x".repeat(1024 * 1024)).unwrap_err();
    assert!(matches!(
        err.primary(),
        docxiom::DocXiomError::Agent(docxiom::error::AgentError::Timeout(1))
    ));
    assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn adapter_usage_is_validated_without_changing_review_text() {
    let fixture = Fixture::new();
    for (usage, valid) in [
        (r#"{"input_tokens":0,"output_tokens":0}"#, true),
        (
            r#"{"input_tokens":9,"output_tokens":3,"cached_input_tokens":10}"#,
            false,
        ),
        (
            r#"{"input_tokens":9,"output_tokens":"private_marker"}"#,
            false,
        ),
    ] {
        let body = format!(
            "cat >/dev/null\nprintf '%s' '{{\"docxiom_agent\":1,\"review\":\"Review completed\",\"usage\":{usage}}}'"
        );
        let config = fixture.script(&body);
        let response = agent::execute(
            &config,
            Task::Review,
            &fixture.0.join("workspace"),
            "evidence",
        )
        .unwrap();
        assert_eq!(response.output, "Review completed");
        assert_eq!(response.usage.is_some(), valid);
    }
}

#[test]
fn model_and_effort_reach_the_script_until_they_are_reset() {
    let f = Fixture::new();
    f.script("printf %s \"${DOCXIOM_MODEL-unset} ${DOCXIOM_EFFORT-unset}\"");
    let path = f.0.join(".docxiom/config.toml");
    let cli = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_DocXiom"))
            .current_dir(&f.0)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let received = || {
        let config = DocxiomConfig::read_existing(&path).unwrap().agent.unwrap();
        agent::execute(&config, Task::Review, &f.0, "")
            .unwrap()
            .output
    };
    cli(&["agent", "script", "agent script.sh"]);
    assert!(cli(&["agent", "show"]).contains("Model: provider default"));
    assert_eq!(received(), "unset unset");
    cli(&["agent", "model", "gpt-6.1-terra"]);
    assert!(cli(&["agent", "show"]).contains("Model: gpt-6.1-terra"));
    assert_eq!(received(), "gpt-6.1-terra unset");
    cli(&["agent", "effort", "low"]);
    assert!(cli(&["agent", "show"]).contains("Effort: low"));
    assert_eq!(received(), "gpt-6.1-terra low");
    cli(&["agent", "effort", "default"]);
    cli(&["agent", "model", "default"]);
    assert_eq!(received(), "unset unset");
    assert!(!fs::read_to_string(&path).unwrap().contains("model"));

    // A hand-written option-like value must not reach the script either.
    fs::write(&path, "[agent]\nmodel = \"--private_marker\"").unwrap();
    let err = DocxiomConfig::read_existing(&path).unwrap_err();
    assert!(!err.to_string().contains("private_marker"));
}
