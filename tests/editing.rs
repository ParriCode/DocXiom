//! Measure documentation edits against the sandbox with simulated agents.
//!
//! The agent proposes changes to inline notes named `note-N.md`, never the vault. These
//! tests check the workflow and its measurement, so they spend no tokens. See
//! `evaluation.rs` to score a real agent with the same functions.
#![cfg(unix)]

mod sandbox;

use docxiom::{
    Diagnose,
    agent::AgentConfig,
    workflow::{Proposal, propose_edits},
};
use sandbox::{agent::Fixture, config, read_notes, scenarios};
use std::{fs, os::unix::fs::PermissionsExt, process::Command};

/// Propose edits and check that the vault stays untouched.
fn edit(f: &Fixture, body: &str) -> docxiom::Result<Proposal> {
    let result = propose_edits(&f.config(body), None);
    let vault = read_notes(&f.temp.path().join("root/docs"));
    assert_eq!(vault, f.vault, "vault changed");
    result
}

#[test]
fn a_correct_agent_solves_every_scenario() {
    for (name, case) in scenarios() {
        let f = Fixture::new(&name, case);
        let proposal = edit(&f, "decide solve").unwrap();
        let score = f.score(&proposal);
        assert_eq!(
            score.corrected.len(),
            f.case.relevant.len(),
            "{name}: {score:?}"
        );
        assert!(
            score.missed.is_empty() && score.unexpected.is_empty(),
            "{name}: {score:?}"
        );
        assert!(proposal.decisions.iter().all(|d| d.reason == "Simulated"));
        let usage = proposal.metrics.unwrap().usage.unwrap();
        assert_eq!((usage.input_tokens, usage.output_tokens), (900, 100));
        assert_eq!(proposal.report.sources[0].omitted_lines, 0);
    }
}

#[test]
fn wrong_edits_that_pass_the_checks_lower_the_score() {
    for (name, case) in scenarios() {
        let f = Fixture::new(&name, case);
        // Doing nothing is right only when readers need no update.
        let idle = edit(&f, "decide no").unwrap();
        assert!(idle.decisions.iter().all(|d| d.text.is_none()));
        let idle = f.score(&idle);
        assert!(idle.corrected.is_empty() && idle.unexpected.is_empty());
        assert_eq!(idle.missed.len(), f.case.relevant.len(), "{name}");

        // Structural checks cannot detect useless edits, but the score does.
        let noise = "decide noise";
        let careless = f.score(&edit(&f, noise).unwrap());
        assert_eq!(careless.missed.len(), f.case.relevant.len(), "{name}");
        assert!(!careless.unexpected.is_empty(), "{name}");
        assert_eq!(careless.quality().precision(), Some(0.0));
    }
}

#[test]
fn damaged_proposals_are_rejected_as_a_whole() {
    let f = Fixture::named("service-port");
    let cases = [
        ("", "EDIT-002"),
        ("echo private_marker", "EDIT-002"),
        ("decide no | jq 'del(.changes[0])'", "EDIT-002"),
        ("decide no | jq '.changes[0].reason=\"\"'", "EDIT-002"),
        (
            "decide no | jq '.changes[0].note=\"../private_marker\"'",
            "EDIT-002",
        ),
        ("decide no | jq '.changes += [.changes[0]]'", "EDIT-002"),
        ("decide no | jq '.changes[0].action=\"rename\"'", "EDIT-002"),
        ("decide no | jq '.changes[0].content=\"extra\"'", "EDIT-002"),
        ("decide yes", "EDIT-004"),
        (
            r#"decide no | jq '.changes[0]+={action:"edit",edits:[{find:"private_marker",replace:"x"}]}'"#,
            "EDIT-004",
        ),
        (
            r#"decide no | jq '.changes[0]+={action:"edit",edits:[{find:"---",replace:"x"}]}'"#,
            "EDIT-004",
        ),
        (
            r#"decide no | jq '.changes[0]+={action:"edit",edits:[{find:"tipo:",replace:"x"},{find:"tipo",replace:"y"}]}'"#,
            "EDIT-004",
        ),
        (
            r#"decide no | jq '.changes[0]+={action:"rewrite",content:"text"}'"#,
            "EDIT-005",
        ),
        (
            r#"decide noise | jq '.changes[0].content+="[[private_marker]]"'"#,
            "EDIT-006",
        ),
    ];
    for (body, code) in cases {
        let Err(error) = edit(&f, body) else {
            panic!("accepted: {body}")
        };
        let report = error
            .diagnose()
            .failure("Could not update the documentation");
        assert_eq!(report.code.to_string(), code, "{body}");
        assert!(report.reason.is_some() && report.solution.is_some());
        assert!(!format!("{report:#}").contains("private_marker"), "{body}");
    }
    // A valid new link and a failed attempt before it do not block a good proposal.
    let linked = edit(&f,r#"decide no | jq '.changes[0]+={review:true,action:"edit",edits:[{find:"8 horas",replace:"9 horas"},{find:"email",replace:"[[Glosario]]"}]}'"#).unwrap();
    let first = &linked.decisions[0];
    let text = first.text.as_ref().unwrap();
    assert!(first.review && text.contains("9 horas") && text.contains("[[Glosario]]"));

    // Rejected attempts also spend tokens, so their usage is recorded.
    let metrics = f.temp.path().join("root/.docxiom/metrics");
    let records: Vec<serde_json::Value> = fs::read_dir(metrics)
        .unwrap()
        .map(|entry| serde_json::from_slice(&fs::read(entry.unwrap().path()).unwrap()).unwrap())
        .collect();
    assert_eq!(records.len(), cases.len() + 1);
    assert!(
        records
            .iter()
            .all(|r| r["task"] == "edit" && r["usage"]["input_tokens"] == 900)
    );
    assert_eq!(records.iter().filter(|r| r["succeeded"] == true).count(), 1);
}

#[test]
fn edits_receive_complete_changes_or_none() {
    let f = Fixture::named("service-port");
    let source = f.temp.path().join("root/source");
    let change = |text: &str| {
        fs::write(source.join("config/app.toml"), text).unwrap();
        let out = Command::new("git")
            .current_dir(&source)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
            ])
            .args(["-c", "commit.gpgsign=false", "commit", "-qam", "change"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
    };
    // The last line is beyond the 40 that a review shows.
    change(&format!("{}last_marker = 1\n", "filler = 0\n".repeat(60)));
    let proposal = edit(&f, "decide no").unwrap();
    assert!(
        proposal.report.sources[0]
            .changes
            .iter()
            .any(|c| c.text.contains("last_marker"))
    );

    change(&"filler = 1\n".repeat(20_000));
    let error = edit(&f, "exit 9").err().unwrap();
    assert_eq!(error.diagnose().code.to_string(), "EDIT-001");

    // With an empty revision range there are no source changes, so the agent never starts.
    fs::remove_dir_all(f.temp.path().join("root/.docxiom/metrics")).unwrap();
    change("zzqx\n");
    let mut unrelated = config(&f.temp.path().join("root"));
    unrelated.agent = Some(AgentConfig {
        script: "/missing".into(),
        ..AgentConfig::default()
    });
    let proposal = propose_edits(&unrelated, Some("HEAD")).unwrap();
    assert!(proposal.decisions.is_empty() && proposal.metrics.is_none());
}

#[test]
fn codex_is_read_only_and_uses_a_schema_for_edits() {
    let temp = tempfile::tempdir().unwrap();
    let fake = temp.path().join("codex");
    // The arguments return as the review text.
    fs::write(
        &fake,
        r#"#!/bin/sh
cat >/dev/null
printf '{"type":"item.completed","item":{"type":"agent_message","text":"%s"}}' "$*"
"#,
    )
    .unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o700)).unwrap();
    let mut paths = vec![temp.path().to_owned()];
    paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let arguments = |task: &str| {
        let out = Command::new(concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/codex.sh"))
            .env("PATH", std::env::join_paths(&paths).unwrap())
            .env("DOCXIOM_WORKSPACE", temp.path())
            .env("DOCXIOM_TASK", task)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    for task in ["review", "unknown"] {
        assert!(arguments(task).contains("--sandbox read-only"));
    }
    let edit = arguments("edit");
    assert!(
        edit.contains("--sandbox read-only")
            && edit.contains("--output-schema")
            && !edit.contains("workspace-write")
    );
}
