//! Simulated agents and edit scores shared by the workflow tests.
#![allow(dead_code)] // Each test binary uses a different subset.

use super::{Case, config, generate, read_notes, scenarios};
use docxiom::{agent::AgentConfig, config::DocxiomConfig, metrics::Evaluation, workflow::Proposal};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    os::unix::fs::PermissionsExt,
};

pub type Notes = BTreeMap<String, String>;

/// Result of one editing attempt.
#[derive(Debug, Default, PartialEq)]
pub struct Score {
    pub corrected: BTreeSet<String>,
    /// Relevant notes that keep outdated text or lack the correct one.
    pub missed: BTreeSet<String>,
    /// Other notes that were changed, created or deleted.
    pub unexpected: BTreeSet<String>,
}

impl Score {
    pub fn quality(&self) -> Evaluation {
        Evaluation {
            true_positives: self.corrected.len() as u64,
            false_positives: self.unexpected.len() as u64,
            false_negatives: self.missed.len() as u64,
        }
    }
}

pub fn score(case: &Case, before: &Notes, after: &Notes) -> Score {
    let mut score = Score::default();
    for (note, edit) in &case.relevant {
        let corrected = after.get(note).is_some_and(|text| {
            !text.contains(&edit.before)
                && std::iter::once(&edit.after)
                    .chain(&edit.equivalent)
                    .any(|wording| text.contains(wording))
        });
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
pub fn solve(case: &Case, notes: &Notes) -> Notes {
    let mut solved = notes.clone();
    for (note, edit) in &case.relevant {
        let text = solved.get_mut(note).unwrap();
        *text = text.replace(&edit.before, &edit.after);
    }
    solved
}

/// Parse the inline Markdown in these fixtures and simulate a structured reply.
const HELPERS: &str = r#"
set -eu
test "$DOCXIOM_TASK" = edit
test ! -e index.toon && test ! -e note-1.md
notes=$(jq -Rs 'split("\n\nMarkdown ")[1:] | map(
    capture("^(?<note>note-[0-9]+.md) \"(?<path>[^\"]+)\" [^\\n]+\\n(?<text>.*)$";"m")
)' )
decide() {
    printf %s "$notes" | jq -c --arg mode "$1" --slurpfile solution "$SOLUTION" '
    {changes:map(
        . as $n |
        (if $mode=="solve" then $solution[0][$n.path]
         elif $mode=="noise" then .text+"extra"
         elif $mode=="updated" then .text|gsub("9090";"7070")
         else .text end) as $new |
        {note,review:false,reason:"Simulated"} +
        (if $new != $n.text or $mode=="yes" then {action:"rewrite",content:$new}
         else {action:"keep"} end)
    )}'
}
"#;

/// Generate one scenario and run a simulated agent through the real workflow.
pub struct Fixture {
    pub temp: tempfile::TempDir,
    pub case: Case,
    pub vault: Notes,
}

impl Fixture {
    pub fn new(name: &str, case: Case) -> Self {
        let temp = tempfile::tempdir().unwrap();
        generate(name, &temp.path().join("root"));
        let vault = read_notes(&temp.path().join("root/docs"));
        fs::write(
            temp.path().join("solution"),
            serde_json::to_vec(&solve(&case, &vault)).unwrap(),
        )
        .unwrap();
        Self { temp, case, vault }
    }

    pub fn named(name: &str) -> Self {
        let (_, case) = scenarios().into_iter().find(|(n, _)| n == name).unwrap();
        Self::new(name, case)
    }

    /// Configure a simulated agent that runs `body` after the shared helpers.
    pub fn config(&self, body: &str) -> DocxiomConfig {
        let script = self.temp.path().join("agent.sh");
        let solution = self.temp.path().join("solution");
        fs::write(
            &script,
            format!(
                "#!/bin/sh\nSOLUTION='{}'{HELPERS}\nreply=$(\n:\n{body}\n)\njq -n --arg review \"$reply\" '{{docxiom_agent:1,$review,usage:{{input_tokens:900,output_tokens:100}}}}'\n",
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
        config
    }

    /// Return the vault with the accepted edits, without writing them.
    pub fn apply(&self, proposal: &Proposal) -> Notes {
        let mut after = self.vault.clone();
        for decision in &proposal.decisions {
            if decision.action == docxiom::workflow::NoteAction::Delete {
                after.remove(decision.note.to_str().unwrap());
            } else if let Some(text) = &decision.text {
                let note = decision.note.to_str().unwrap().to_owned();
                after.insert(note, text.clone());
            }
        }
        after
    }

    pub fn score(&self, proposal: &Proposal) -> Score {
        score(&self.case, &self.vault, &self.apply(proposal))
    }
}
