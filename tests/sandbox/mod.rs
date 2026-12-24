//! Shared access to the fictional repositories in `sandbox/`.
//! Every call generates new Git repositories in a directory chosen by the test.

#[cfg(unix)]
pub mod agent;
pub mod display;

use docxiom::config::DocxiomConfig;
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    process::{Command, Output},
};

pub const ROOT: &str = env!("CARGO_MANIFEST_DIR");

/// Human expectations for one source change.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // Each test binary reads a different subset.
pub struct Case {
    pub summary: String,
    /// Notes a reader needs updated, with the text that must change.
    /// Empty when the change has no effect on readers.
    pub relevant: BTreeMap<String, Edit>,
    pub baseline: Baseline,
}

/// Values that show whether one note was corrected, not how well it reads.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    /// Outdated text present in the original note.
    pub before: String,
    /// Text that must replace every occurrence.
    pub after: String,
    /// Other wordings with the same meaning, such as `una hora` for `1 hora`.
    #[serde(default)]
    pub equivalent: Vec<String>,
}

/// Selection accepted for the current ranking, not the desired result.
#[derive(Default, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Baseline {
    pub missed: BTreeSet<String>,
    pub false_positives: usize,
    /// One-based position of the best relevant note, absent when none is selected.
    pub first_relevant: Option<usize>,
}

pub fn scenarios() -> Vec<(String, Case)> {
    let mut cases: Vec<_> = fs::read_dir(Path::new(ROOT).join("sandbox/scenarios"))
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().unwrap();
            let text = fs::read_to_string(entry.path().join("case.toml")).unwrap();
            let case = toml::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
            (name, case)
        })
        .collect();
    cases.sort_by(|a, b| a.0.cmp(&b.0));
    assert!(!cases.is_empty());
    cases
}

pub fn script(scenario: &str, destination: &Path) -> Output {
    Command::new(Path::new(ROOT).join("scripts/sandbox.sh"))
        .arg(scenario)
        .arg(destination)
        .output()
        .unwrap()
}

pub fn generate(scenario: &str, destination: &Path) {
    let output = script(scenario, destination);
    assert!(
        output.status.success(),
        "{scenario}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

pub fn config(root: &Path) -> DocxiomConfig {
    let mut config = DocxiomConfig::read_existing(&root.join(".docxiom/config.toml")).unwrap();
    // Generated paths are relative to the sandbox, not to the test process.
    for repository in &mut config.git_repositories {
        repository.path = root.join(&repository.path);
    }
    config.git_knowledge_database = config.git_knowledge_database.map(|path| root.join(path));
    config
}

/// Read every note of a vault directory by relative path.
pub fn read_notes(root: &Path) -> BTreeMap<String, String> {
    fn collect(root: &Path, folder: &Path, notes: &mut BTreeMap<String, String>) {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect(root, &path, notes);
            } else if path.extension().is_some_and(|e| e == "md") {
                let name = path.strip_prefix(root).unwrap().to_str().unwrap();
                notes.insert(name.to_owned(), fs::read_to_string(&path).unwrap());
            }
        }
    }
    let mut notes = BTreeMap::new();
    collect(root, root, &mut notes);
    notes
}
