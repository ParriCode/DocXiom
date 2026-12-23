//! Measure which sandbox notes a scan selects, without calling an agent.
//!
//! Each case in `sandbox/scenarios` names the notes a reader would need updated
//! and records the accepted result. Known misses stay visible in that baseline.
//! See `sandbox/README.md` before changing expectations.
#![cfg(unix)]

mod sandbox;

use docxiom::{analysis, cli::console, metrics::Evaluation};
use sandbox::{Baseline, Case, Edit, ROOT, config, generate, read_notes, scenarios, script};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn scan(root: &Path) -> analysis::ScanReport {
    analysis::report(&config(root), None).unwrap()
}

fn evaluate(relevant: &BTreeMap<String, Edit>, selected: &[String]) -> (Baseline, Evaluation) {
    let result = Baseline {
        missed: relevant
            .keys()
            .filter(|note| !selected.contains(note))
            .cloned()
            .collect(),
        false_positives: selected
            .iter()
            .filter(|n| !relevant.contains_key(*n))
            .count(),
        first_relevant: selected
            .iter()
            .position(|note| relevant.contains_key(note))
            .map(|i| i + 1),
    };
    let quality = Evaluation {
        true_positives: (relevant.len() - result.missed.len()) as u64,
        false_positives: result.false_positives as u64,
        false_negatives: result.missed.len() as u64,
    };
    (result, quality)
}

const GREEN: &str = "32";
const YELLOW: &str = "33";
const RED: &str = "31";
const DIM: &str = "2";
const BOLD: &str = "1";

/// Pad before calling: ANSI codes would count towards the format width.
fn paint(code: &str, text: &str) -> String {
    if console::color_enabled(&std::io::stdout()) {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.to_owned()
    }
}

/// Draw a fixed-width bar. A ratio without a reference stays empty.
fn bar(value: Option<f64>) -> String {
    let Some(value) = value else {
        return paint(DIM, &format!("{:<10} {:>4}", "··········", "n/a"));
    };
    let filled = (value * 10.0).round() as usize;
    let color = match value {
        v if v >= 0.8 => GREEN,
        v if v >= 0.4 => YELLOW,
        _ => RED,
    };
    let blocks = "█".repeat(filled) + &"░".repeat(10 - filled);
    paint(color, &format!("{blocks} {:>3.0}%", value * 100.0))
}

fn row(name: &str, quality: &Evaluation) -> String {
    let found = quality.true_positives;
    let expected = found + quality.false_negatives;
    format!(
        "  {}  {}  {}  {:>5}  {:>5}\n",
        paint(BOLD, &format!("{name:<20}")),
        bar(quality.recall()),
        bar(quality.precision()),
        format!("{found}/{expected}"),
        quality.false_positives
    )
}

/// List relevant notes with their rank, then misses, then the rest wrapped to 76 columns.
fn details(name: &str, case: &Case, selected: &[String], missed: &BTreeSet<String>) -> String {
    let mut text = format!("\n  {}\n  {}\n", paint(BOLD, name), case.summary);
    if case.relevant.is_empty() {
        text += &paint(DIM, "    No notes should be selected\n");
    }
    for (i, note) in selected.iter().enumerate() {
        if case.relevant.contains_key(note) {
            text += &paint(GREEN, &format!("    ✓ #{:<3} {note}\n", i + 1));
        }
    }
    for note in missed {
        text += &paint(RED, &format!("    ✗ miss {note}\n"));
    }
    let mut line = String::from("    + extra");
    let extra: Vec<_> = selected
        .iter()
        .filter(|note| !case.relevant.contains_key(*note))
        .collect();
    for (i, note) in extra.iter().enumerate() {
        let separator = if i + 1 < extra.len() { "," } else { "" };
        if line.chars().count() + note.chars().count() + 2 > 76 {
            text += &paint(DIM, &format!("{line}\n"));
            line = " ".repeat(10);
        }
        line += &format!(" {note}{separator}");
    }
    if !extra.is_empty() {
        text += &paint(DIM, &format!("{line}\n"));
    }
    text
}

#[test]
fn selection_matches_the_accepted_baseline() {
    let temp = tempfile::tempdir().unwrap();
    let mut differences = Vec::new();
    let mut total = Evaluation {
        true_positives: 0,
        false_positives: 0,
        false_negatives: 0,
    };
    let rule = paint(DIM, &format!("  {}\n", "─".repeat(68)));
    let mut table = format!(
        "\n  {}\n\n  {:<20}  {:<15}  {:<15}  {:>5}  {:>5}\n{rule}",
        paint(BOLD, "SELECTION QUALITY"),
        "Scenario",
        "Recall",
        "Precision",
        "Found",
        "Extra"
    );
    let mut notes = String::new();
    for (name, case) in scenarios() {
        let root = temp.path().join(&name);
        generate(&name, &root);
        let selected: Vec<_> = scan(&root).sources[0]
            .documents
            .iter()
            .map(|note| note.document.clone())
            .collect();
        let (result, quality) = evaluate(&case.relevant, &selected);
        table += &row(&name, &quality);
        notes += &details(&name, &case, &selected, &result.missed);
        total.true_positives += quality.true_positives;
        total.false_positives += quality.false_positives;
        total.false_negatives += quality.false_negatives;
        if result != case.baseline {
            differences.push(format!(
                "{name}: {}\n  accepted {:?}\n  current  {result:?}",
                case.summary, case.baseline
            ));
        }
    }
    table += &rule;
    table += &row("Total", &total);
    // Print once so results from parallel tests cannot split the report.
    println!("{table}{notes}");
    // Improvements fail too, so an outdated baseline cannot hide a later regression.
    assert!(
        differences.is_empty(),
        "Selection changed. Fix regressions, or record reviewed results in case.toml.\n{}",
        differences.join("\n")
    );
}

#[test]
fn expectations_and_links_refer_to_existing_notes() {
    let notes = read_notes(&Path::new(ROOT).join("sandbox/docs"));
    for (name, case) in scenarios() {
        for note in &case.baseline.missed {
            assert!(notes.contains_key(note), "{name}: missing note {note}");
        }
        for (note, edit) in &case.relevant {
            let text = notes
                .get(note)
                .unwrap_or_else(|| panic!("{name}: missing note {note}"));
            assert!(
                text.contains(&edit.before),
                "{name}: {note} is not outdated"
            );
            assert!(
                !text.contains(&edit.after),
                "{name}: {note} is already correct"
            );
        }
    }
    for (note, text) in &notes {
        for link in text.split("[[").skip(1) {
            let target = link.split("]]").next().unwrap();
            assert!(
                notes.contains_key(&format!("{target}.md")),
                "{note}: broken link {target}"
            );
        }
    }
}

#[test]
fn generated_repositories_are_reproducible_and_usable_from_the_cli() {
    let temp = tempfile::tempdir().unwrap();
    let cli = |root: &PathBuf| {
        let output = Command::new(env!("CARGO_BIN_EXE_DocXiom"))
            .current_dir(root)
            .args(["scan", "--toon"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };
    let first = temp.path().join("first");
    let second = temp.path().join("second copy");
    generate("service-port", &first);
    generate("service-port", &second);
    let report = cli(&first);
    // The payload contains commit IDs, so equality covers both histories.
    assert_eq!(report, cli(&second));
    assert!(report.contains("deploy/compose.yml"));

    // Pending documentation edits stay untouched and out of the evidence.
    let note = first.join("docs/Glosario.md");
    fs::write(&note, "pending edit").unwrap();
    assert_eq!(report, cli(&first));
    assert_eq!(fs::read_to_string(&note).unwrap(), "pending edit");

    // A second run must not replace manual experiments.
    let repeated = script("service-port", &first);
    assert_eq!(repeated.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&repeated.stderr).contains("already exists"));
    assert_eq!(fs::read_to_string(&note).unwrap(), "pending edit");

    let unknown = temp.path().join("unknown");
    let rejected = script("missing-scenario", &unknown);
    assert_eq!(rejected.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("service-port"));
    assert!(!unknown.exists());
}
