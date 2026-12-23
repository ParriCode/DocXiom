//! Measure documentation edits against the sandbox with simulated agents.
//!
//! The agent edits temporary copies named `note-N.md`, never the vault. These
//! tests check the workflow and its measurement, so they spend no tokens. A real
//! agent will be scored with the same [`score`] function.
#![cfg(unix)]

mod sandbox;

use docxiom::{
    Diagnose,
    agent::AgentConfig,
    metrics::Evaluation,
    workflow::{Proposal, propose_edits},
};
use sandbox::{Case, config, generate, read_notes, scenarios};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    os::unix::fs::PermissionsExt,
    process::Command,
};

type Notes = BTreeMap<String, String>;

/// Result of one editing attempt.
#[derive(Debug, Default, PartialEq)]
struct Score {
    corrected: BTreeSet<String>,
    /// Relevant notes that keep outdated text or lack the correct one.
    missed: BTreeSet<String>,
    /// Other notes that were changed, created or deleted.
    unexpected: BTreeSet<String>,
}

impl Score {
    fn quality(&self) -> Evaluation {
        Evaluation {
            true_positives: self.corrected.len() as u64,
            false_positives: self.unexpected.len() as u64,
            false_negatives: self.missed.len() as u64,
        }
    }
}

fn score(case: &Case, before: &Notes, after: &Notes) -> Score {
    let mut score = Score::default();
    for (note, edit) in &case.relevant {
        let corrected = after
            .get(note)
            .is_some_and(|text| !text.contains(&edit.before) && text.contains(&edit.after));
        let notes = if corrected {
            &mut score.corrected
        } else {
            &mut score.missed
        };
        notes.insert(note.clone());
    }
    score.unexpected = before
        .keys()
        .chain(after.keys())
        .filter(|note| !case.relevant.contains_key(*note) && before.get(*note) != after.get(*note))
        .cloned()
        .collect();
    score
}

/// Apply the expected replacements, as a perfect agent would.
fn solve(case: &Case, notes: &Notes) -> Notes {
    let mut solved = notes.clone();
    for (note, edit) in &case.relevant {
        let text = solved.get_mut(note).unwrap();
        *text = text.replace(&edit.before, &edit.after);
    }
    solved
}

/// Shell commands shared by simulated agents. `$SOLUTION` is a corrected vault.
const HELPERS: &str = r#"
set -eu
cat >/dev/null
test "$DOCXIOM_TASK" = edit
original() { sed -n "s/^\"$1\": \"\{0,1\}\(.*\.md\)\"\{0,1\}$/\1/p" index.toon; }
decide() {
    separator='{'
    for note in note-*.md; do
        printf '%s"%s":{"changed":%s,"reason":"Simulated"}' "$separator" "$note" "$($1 "$note")"
        separator=','
    done
    printf '}'
}
yes() { echo true; }
no() { echo false; }
solve() {
    if cmp -s "$1" "$SOLUTION/$(original "$1")"; then echo false; else
        cp "$SOLUTION/$(original "$1")" "$1"
        echo true
    fi
}
"#;

/// Generate one scenario and run a simulated agent through the real workflow.
struct Fixture {
    temp: tempfile::TempDir,
    case: Case,
    vault: Notes,
}

impl Fixture {
    fn new(name: &str, case: Case) -> Self {
        let temp = tempfile::tempdir().unwrap();
        generate(name, &temp.path().join("root"));
        let vault = read_notes(&temp.path().join("root/docs"));
        for (note, text) in solve(&case, &vault) {
            let path = temp.path().join("solution").join(note);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        Self { temp, case, vault }
    }

    fn named(name: &str) -> Self {
        let (_, case) = scenarios().into_iter().find(|(n, _)| n == name).unwrap();
        Self::new(name, case)
    }

    fn edit(&self, body: &str) -> docxiom::Result<Option<Proposal>> {
        let script = self.temp.path().join("agent.sh");
        let solution = self.temp.path().join("solution");
        let usage = r#"{"docxiom_agent":1,"review":"Done","usage":{"input_tokens":900,"output_tokens":100}}"#;
        fs::write(
            &script,
            format!(
                "#!/bin/sh\nSOLUTION='{}'{HELPERS}{body}\nprintf '%s' '{usage}'\n",
                solution.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
        let root = self.temp.path().join("root");
        let mut config = config(&root);
        config.agent = Some(AgentConfig {
            script,
            ..AgentConfig::default()
        });
        let result = propose_edits(&config, None);
        assert_eq!(read_notes(&root.join("docs")), self.vault, "vault changed");
        result
    }

    fn score(&self, proposal: &Proposal) -> Score {
        let mut after = self.vault.clone();
        for decision in &proposal.decisions {
            if let Some(text) = &decision.text {
                let note = decision.note.to_str().unwrap().to_owned();
                after.insert(note, text.clone());
            }
        }
        score(&self.case, &self.vault, &after)
    }
}

#[test]
fn a_correct_agent_solves_every_scenario() {
    for (name, case) in scenarios() {
        let f = Fixture::new(&name, case);
        let proposal = f.edit("decide solve > decisions.json").unwrap().unwrap();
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
        let usage = proposal.metrics.usage.unwrap();
        assert_eq!((usage.input_tokens, usage.output_tokens), (900, 100));
        assert_eq!(proposal.report.sources[0].omitted_lines, 0);
    }
}

#[test]
fn wrong_edits_that_pass_the_checks_lower_the_score() {
    for (name, case) in scenarios() {
        let f = Fixture::new(&name, case);
        // Doing nothing is right only when readers need no update.
        let idle = f.edit("decide no > decisions.json").unwrap().unwrap();
        assert!(idle.decisions.iter().all(|d| d.text.is_none()));
        let idle = f.score(&idle);
        assert!(idle.corrected.is_empty() && idle.unexpected.is_empty());
        assert_eq!(idle.missed.len(), f.case.relevant.len(), "{name}");

        // Structural checks cannot detect useless edits, but the score does.
        let noise =
            "for note in note-*.md; do echo extra >> \"$note\"; done\ndecide yes > decisions.json";
        let careless = f.score(&f.edit(noise).unwrap().unwrap());
        assert_eq!(careless.missed.len(), f.case.relevant.len(), "{name}");
        assert!(!careless.unexpected.is_empty(), "{name}");
        assert_eq!(careless.quality().precision(), Some(0.0));
    }
}

#[test]
fn damaged_proposals_are_rejected_as_a_whole() {
    let f = Fixture::named("service-port");
    let solved = "decide solve > decisions.json\n";
    for (body, code) in [
        ("", "EDIT-002"),
        ("echo private_marker > decisions.json", "EDIT-002"),
        (
            r#"echo '{"note-1.md":{"changed":false,"reason":"x"}}' > decisions.json"#,
            "EDIT-002",
        ),
        (
            "decide no | sed 's/Simulated//' > decisions.json",
            "EDIT-002",
        ),
        (
            "decide no | sed 's/note-1/note-99/' > decisions.json",
            "EDIT-002",
        ),
        (
            "decide solve > decisions.json; echo x > private_marker.md",
            "EDIT-003",
        ),
        ("decide solve > decisions.json; rm note-1.md", "EDIT-003"),
        (
            "decide solve > decisions.json; rm note-1.md; ln -s /etc/passwd note-1.md",
            "EDIT-003",
        ),
        ("decide yes > decisions.json", "EDIT-004"),
        (
            "decide no > decisions.json; echo private_marker >> note-1.md",
            "EDIT-004",
        ),
        (
            "echo text > note-1.md; decide no | sed '1s/false/true/' > decisions.json",
            "EDIT-005",
        ),
        (
            "sed -i.bak 's/^tipo:.*/tipo: [private_marker/' note-1.md; rm *.bak; decide no | sed '1s/false/true/' > decisions.json",
            "EDIT-005",
        ),
        (
            "echo '[[private_marker]]' >> note-1.md; decide no | sed '1s/false/true/' > decisions.json",
            "EDIT-006",
        ),
        (
            "printf '\\377' >> note-1.md; decide no | sed '1s/false/true/' > decisions.json",
            "EDIT-007",
        ),
    ] {
        let Err(error) = f.edit(body) else {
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
    let linked = f.edit(&format!("{solved}echo '[[Glosario]]' >> note-1.md\ndecide yes >/dev/null\nsed -i.bak 's/\"note-1.md\":{{\"changed\":false/\"note-1.md\":{{\"changed\":true/' decisions.json; rm *.bak"));
    assert!(linked.unwrap().unwrap().decisions[0].text.is_some());

    // Rejected attempts also spend tokens, so their usage is recorded.
    let metrics = f.temp.path().join("root/.docxiom/metrics");
    let records: Vec<serde_json::Value> = fs::read_dir(metrics)
        .unwrap()
        .map(|entry| serde_json::from_slice(&fs::read(entry.unwrap().path()).unwrap()).unwrap())
        .collect();
    assert_eq!(records.len(), 15);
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
    let proposal = f.edit("decide no > decisions.json").unwrap().unwrap();
    assert!(
        proposal.report.sources[0]
            .changes
            .iter()
            .any(|c| c.text.contains("last_marker"))
    );

    change(&"filler = 1\n".repeat(20_000));
    let error = f.edit("exit 9").err().unwrap();
    assert_eq!(error.diagnose().code.to_string(), "EDIT-001");

    // Without related notes there is nothing to edit, so the agent never starts.
    fs::remove_dir_all(f.temp.path().join("root/.docxiom/metrics")).unwrap();
    change("zzqx\n");
    let mut unrelated = config(&f.temp.path().join("root"));
    unrelated.agent = Some(AgentConfig {
        script: "/missing".into(),
        ..AgentConfig::default()
    });
    assert!(propose_edits(&unrelated, Some("HEAD")).unwrap().is_none());
}

#[test]
fn codex_can_write_only_during_an_edit() {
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
    assert!(edit.contains("--sandbox workspace-write") && edit.contains("exclude_slash_tmp=true"));
}
