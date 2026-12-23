//! Measure documentation edits against the sandbox with simulated agents.
//!
//! The agent edits temporary copies named `note-N.md`, never the vault. These
//! tests check the measurement itself, so they spend no tokens. A real agent
//! will be scored with the same [`score`] function.
#![cfg(unix)]

mod sandbox;

use docxiom::{
    agent::{self, AgentConfig, AgentResult},
    metrics::Evaluation,
};
use sandbox::{Case, generate, read_notes, scan, scenarios};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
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

/// Let a simulated agent edit copies of the selected notes.
///
/// `$SOLUTION` holds the corrected copies. Returns the resulting vault, the
/// selected notes and the agent response.
fn edit(root: &Path, case: &Case, body: &str) -> (Notes, Vec<String>, AgentResult) {
    let vault = read_notes(&root.join("docs"));
    let solved = solve(case, &vault);
    let selected: Vec<_> = scan(root).sources[0]
        .documents
        .iter()
        .map(|note| note.document.clone())
        .collect();
    let temp = tempfile::tempdir().unwrap();
    let workspace = temp.path().join("workspace");
    let solution = temp.path().join("solution");
    for (folder, notes) in [(&workspace, &vault), (&solution, &solved)] {
        fs::create_dir(folder).unwrap();
        for (i, note) in selected.iter().enumerate() {
            fs::write(folder.join(format!("note-{}.md", i + 1)), &notes[note]).unwrap();
        }
    }
    let script = temp.path().join("agent.sh");
    let usage =
        r#"{"docxiom_agent":1,"review":"Done","usage":{"input_tokens":900,"output_tokens":100}}"#;
    fs::write(
        &script,
        format!("#!/bin/sh\nset -eu\ncat >/dev/null\nSOLUTION=../solution\n{body}\nprintf '%s' '{usage}'\n"),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let config = AgentConfig {
        script,
        ..AgentConfig::default()
    };
    let response = agent::execute(&config, &workspace, "evidence").unwrap();

    let mut result = vault;
    for note in &selected {
        result.remove(note);
    }
    for (file, text) in read_notes(&workspace) {
        let number = file
            .strip_prefix("note-")
            .and_then(|name| name.strip_suffix(".md")?.parse::<usize>().ok());
        let note = number.and_then(|n| selected.get(n.checked_sub(1)?));
        result.insert(note.unwrap_or(&file).clone(), text);
    }
    (result, selected, response)
}

#[test]
fn a_correct_agent_solves_every_scenario_without_touching_the_vault() {
    let temp = tempfile::tempdir().unwrap();
    for (name, case) in scenarios() {
        let root = temp.path().join(&name);
        generate(&name, &root);
        let vault = read_notes(&root.join("docs"));
        let (after, _, response) = edit(&root, &case, "cp \"$SOLUTION\"/*.md .");
        let score = score(&case, &vault, &after);
        assert_eq!(
            score.corrected.len(),
            case.relevant.len(),
            "{name}: {score:?}"
        );
        assert!(
            score.missed.is_empty() && score.unexpected.is_empty(),
            "{name}: {score:?}"
        );
        assert_eq!(read_notes(&root.join("docs")), vault, "{name}");
        let usage = response.usage.unwrap();
        assert_eq!((usage.input_tokens, usage.output_tokens), (900, 100));
    }
}

#[test]
fn wrong_edits_lower_the_score() {
    let temp = tempfile::tempdir().unwrap();
    for (name, case) in scenarios() {
        let root = temp.path().join(&name);
        generate(&name, &root);
        let vault = read_notes(&root.join("docs"));

        // Doing nothing is right only when readers need no update.
        let (after, ..) = edit(&root, &case, ":");
        let idle = score(&case, &vault, &after);
        assert!(idle.corrected.is_empty() && idle.unexpected.is_empty());
        assert_eq!(idle.missed.len(), case.relevant.len(), "{name}");

        // Touching every note keeps the old text and disturbs unrelated notes.
        let noise = "for note in note-*.md; do echo extra >> \"$note\"; done; echo new > Extra.md";
        let (after, selected, _) = edit(&root, &case, noise);
        let careless = score(&case, &vault, &after);
        let unrelated = selected
            .iter()
            .filter(|note| !case.relevant.contains_key(*note))
            .count();
        assert_eq!(careless.missed.len(), case.relevant.len(), "{name}");
        assert_eq!(careless.unexpected.len(), unrelated + 1, "{name}");
        assert!(careless.unexpected.contains("Extra.md"));
        assert_eq!(careless.quality().precision(), Some(0.0));

        // Deleting a note must never count as a correction.
        let (after, ..) = edit(&root, &case, "rm note-*.md");
        let deleted = score(&case, &vault, &after);
        assert!(deleted.corrected.is_empty());
        assert_eq!(deleted.unexpected.len(), unrelated, "{name}");
    }
}
