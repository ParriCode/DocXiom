//! Score documentation edits and token usage over every sandbox scenario.
//!
//! The simulated evaluation checks this harness for free. The real one is
//! ignored by default because it sends the fictional notes to a model:
//!
//! ```bash
//! cargo test --test evaluation -- --ignored --nocapture
//! ```
//!
//! `DOCXIOM_SCENARIO` limits it to one scenario and `DOCXIOM_AGENT` selects
//! another adapter. `DOCXIOM_MODEL` and
//! `DOCXIOM_EFFORT` select the model and its reasoning effort. Results are kept in `target/evaluation/`.
#![cfg(unix)]

mod sandbox;

use docxiom::{
    Diagnose,
    agent::{AgentConfig, AgentUsage},
    config::DocxiomConfig,
    metrics::Evaluation,
    workflow::propose_edits,
};
use sandbox::{
    agent::{Fixture, Notes, Score},
    display::{BOLD, DIM, GREEN, RED, YELLOW, bar, paint, wrap},
    scenarios,
};
use std::{
    collections::BTreeMap,
    env,
    fmt::Write,
    fs,
    path::{Path, PathBuf},
};

/// Counts of one scenario. A rejected proposal corrects nothing.
#[derive(Default)]
struct Row {
    name: String,
    score: Score,
    usage: Option<AgentUsage>,
    seconds: f64,
    summary: String,
    /// Why each missed or unexpected note ended as it did.
    reasons: BTreeMap<String, String>,
    /// Public error code when the proposal was not accepted.
    failure: Option<String>,
}

fn write_notes(root: &Path, notes: &Notes) {
    for (note, text) in notes {
        let path = root.join(note);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

/// Edit one freshly generated scenario and keep the result for a manual review.
fn measure(f: &Fixture, name: &str, config: &DocxiomConfig, output: &Path) -> Row {
    let started = std::time::Instant::now();
    let result = propose_edits(config, None);
    let mut row = Row {
        name: name.to_owned(),
        summary: f.case.summary.clone(),
        seconds: started.elapsed().as_secs_f64(),
        ..Row::default()
    };
    let directory = output.join(name);
    match result {
        Ok(proposal) => {
            let after = f.apply(&proposal);
            write_notes(&directory.join("before"), &f.vault);
            write_notes(&directory.join("after"), &after);
            let mut reasons = String::new();
            for decision in &proposal.decisions {
                use docxiom::workflow::NoteAction;
                let mark = match decision.action {
                    NoteAction::Create => "created",
                    NoteAction::Delete => "deleted",
                    NoteAction::Keep => "unchanged",
                    NoteAction::Update => "updated",
                };
                let mark = if decision.review {
                    format!("{mark} (needs review)")
                } else {
                    mark.to_owned()
                };
                let note = decision.note.display();
                writeln!(reasons, "- {mark} {note}: {}", decision.reason).unwrap();
            }
            fs::write(directory.join("decisions.md"), reasons).unwrap();
            row.score = f.score(&proposal);
            for decision in proposal.decisions {
                let note = decision.note.to_str().unwrap().to_owned();
                // An edited note can miss only because the agent worded it differently.
                let reason = match (f.case.relevant.get(&note), decision.text) {
                    (Some(edit), Some(_)) => format!(
                        "Edited, but expected \"{}\" instead of \"{}\". Check the diff. Agent: {}",
                        edit.after, edit.before, decision.reason
                    ),
                    _ => decision.reason,
                };
                row.reasons.insert(note, reason);
            }
            row.usage = proposal.metrics.and_then(|metrics| metrics.usage);
        }
        Err(error) => {
            row.score = sandbox::agent::score(&f.case, &f.vault, &f.vault);
            row.failure = Some(error.diagnose().code.to_string());
            // Rejected attempts also spend tokens. Their record has the usage.
            row.usage = recorded_usage(f);
        }
    }
    row
}

fn recorded_usage(f: &Fixture) -> Option<AgentUsage> {
    let entry = fs::read_dir(f.temp.path().join("root/.docxiom/metrics"))
        .ok()?
        .next()?;
    let json: serde_json::Value =
        serde_json::from_slice(&fs::read(entry.ok()?.path()).ok()?).ok()?;
    serde_json::from_value(json["usage"].clone()).ok()
}

fn percent(value: Option<f64>) -> String {
    value.map_or("-".into(), |v| format!("{:.0}%", v * 100.0))
}

/// Input, cached input and output tokens. Unknown counts stay absent.
type Tokens = [Option<u64>; 3];

fn tokens(row: &Row) -> Tokens {
    let usage = row.usage.as_ref();
    [
        usage.map(|u| u.input_tokens),
        usage.and_then(|u| u.cached_input_tokens),
        usage.map(|u| u.output_tokens),
    ]
}

fn totals(rows: &[Row]) -> (Evaluation, Tokens, f64) {
    let mut total = Evaluation {
        true_positives: 0,
        false_positives: 0,
        false_negatives: 0,
    };
    let mut spent = [Some(0); 3];
    for row in rows {
        let quality = row.score.quality();
        total.true_positives += quality.true_positives;
        total.false_positives += quality.false_positives;
        total.false_negatives += quality.false_negatives;
        // One unknown count makes the total unknown, never smaller.
        for (sum, value) in spent.iter_mut().zip(tokens(row)) {
            *sum = sum.zip(value).map(|(a, b)| a + b);
        }
    }
    (total, spent, rows.iter().map(|r| r.seconds).sum())
}

/// Markdown table saved with the results.
fn table(rows: &[Row]) -> String {
    let mut text = String::from(
        "| Scenario | Recall | Precision | Corrected | Missed | Unexpected | Input | Cached | Output | Seconds | Failure |\n| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |\n",
    );
    let mut line = |name: &str,
                    (quality, tokens, seconds): (Evaluation, Tokens, f64),
                    failure: &str| {
        let [input, cached, output] = tokens.map(|n| n.map_or("-".into(), |n| n.to_string()));
        let (recall, precision) = (percent(quality.recall()), percent(quality.precision()));
        let Evaluation {
            true_positives,
            false_positives,
            false_negatives,
        } = quality;
        writeln!(text, "| {name} | {recall} | {precision} | {true_positives} | {false_negatives} | {false_positives} | {input} | {cached} | {output} | {seconds:.1} | {failure} |").unwrap();
    };
    for row in rows {
        let values = (row.score.quality(), tokens(row), row.seconds);
        line(&row.name, values, row.failure.as_deref().unwrap_or(""));
    }
    line("**Total**", totals(rows), "");
    text
}

/// Group digits so token counts are readable.
fn count(value: Option<u64>) -> String {
    let Some(value) = value else {
        return "n/a".into();
    };
    let digits = value.to_string();
    let groups: Vec<_> = digits
        .as_bytes()
        .rchunks(3)
        .rev()
        .map(|c| str::from_utf8(c).unwrap())
        .collect();
    groups.join(" ")
}

/// Terminal report: quality, cost and the notes that need attention.
fn report(rows: &[Row]) -> String {
    let rule = paint(DIM, &format!("  {}\n", "─".repeat(72)));
    let quality = |name: &str, q: &Evaluation| {
        let expected = q.true_positives + q.false_negatives;
        format!(
            "  {}  {}  {}  {:>7}  {:>7}\n",
            paint(BOLD, &format!("{name:<20}")),
            bar(q.recall()),
            bar(q.precision()),
            format!("{}/{expected}", q.true_positives),
            q.false_positives
        )
    };
    let cost = |name: &str, [input, cached, output]: Tokens, seconds: f64| {
        let new = input.zip(cached).and_then(|(a, b)| a.checked_sub(b));
        format!(
            "  {}  {:>10}  {:>10}  {:>10}  {:>8}\n",
            paint(BOLD, &format!("{name:<20}")),
            count(input),
            count(new),
            count(output),
            format!("{seconds:.0} s")
        )
    };
    let (total, spent, seconds) = totals(rows);
    let mut text = format!(
        "\n  {}\n\n  {:<20}  {:<15}  {:<15}  {:>7}  {:>7}\n{rule}",
        paint(BOLD, "EDIT QUALITY"),
        "Scenario",
        "Recall",
        "Precision",
        "Fixed",
        "Extra"
    );
    for row in rows {
        text += &quality(&row.name, &row.score.quality());
    }
    text += &format!("{rule}{}", quality("Total", &total));
    text += &format!(
        "\n  {}\n\n  {:<20}  {:>10}  {:>10}  {:>10}  {:>8}\n{rule}",
        paint(BOLD, "TOKENS AND TIME"),
        "Scenario",
        "Input",
        "Not cached",
        "Output",
        "Time"
    );
    for row in rows {
        text += &cost(&row.name, tokens(row), row.seconds);
    }
    text += &format!("{rule}{}", cost("Total", spent, seconds));
    text += &format!("\n  {}\n", paint(BOLD, "NOTES"));
    for row in rows {
        text += &format!(
            "\n  {}\n{}",
            paint(BOLD, &row.name),
            wrap("  ", &row.summary)
        );
        if let Some(code) = &row.failure {
            text += &paint(RED, &format!("    ✗ rejected with {code}\n"));
        }
        let Score {
            corrected,
            missed,
            unexpected,
        } = &row.score;
        if corrected.is_empty() && missed.is_empty() && unexpected.is_empty() {
            text += &paint(GREEN, "    ✓ nothing to change, nothing changed\n");
        }
        for note in corrected {
            text += &paint(GREEN, &format!("    ✓ fixed   {note}\n"));
        }
        for (color, mark, notes) in [
            (RED, "✗ missed ", missed),
            (YELLOW, "+ extra  ", unexpected),
        ] {
            for note in notes {
                text += &paint(color, &format!("    {mark} {note}\n"));
                if let Some(reason) = row.reasons.get(note) {
                    text += &paint(DIM, &wrap("              ", reason));
                }
            }
        }
    }
    text
}

#[test]
fn the_harness_scores_good_and_rejected_proposals() {
    let output = tempfile::tempdir().unwrap();
    let mut rows = Vec::new();
    for (name, case) in scenarios() {
        let f = Fixture::new(&name, case);
        // One rejected scenario must lower the total and still count its tokens.
        let body = if name == "request-timeout" {
            "decide yes"
        } else {
            "decide solve"
        };
        rows.push(measure(&f, &name, &f.config(body), output.path()));
    }
    let rejected = rows.iter().find(|r| r.name == "request-timeout").unwrap();
    assert_eq!(rejected.failure.as_deref(), Some("EDIT-004"));
    assert!(rejected.score.corrected.is_empty() && !rejected.score.missed.is_empty());
    let accepted = rows.iter().filter(|r| r.failure.is_none());
    assert!(accepted.clone().count() == rows.len() - 1);
    assert!(
        accepted
            .clone()
            .all(|r| r.score.missed.is_empty() && r.score.unexpected.is_empty())
    );
    // Visible with --nocapture, to preview the report without spending tokens.
    println!("{}", report(&rows));
    let text = table(&rows);
    let total = text.lines().last().unwrap();
    assert!(
        total.contains(&format!(
            "| {} | - | {} |",
            900 * rows.len(),
            100 * rows.len()
        )),
        "{text}"
    );
    let port = output.path().join("service-port");
    assert!(
        fs::read_to_string(port.join("after/Despliegue.md"))
            .unwrap()
            .contains("9090")
    );
    assert!(
        fs::read_to_string(port.join("decisions.md"))
            .unwrap()
            .contains("- updated Despliegue.md")
    );
}

#[test]
#[ignore = "calls a real agent and spends tokens"]
fn real_agent() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let script = env::var_os("DOCXIOM_AGENT").map_or(root.join("scripts/codex.sh"), PathBuf::from);
    let only = env::var("DOCXIOM_SCENARIO").ok();
    let model = env::var("DOCXIOM_MODEL").ok();
    let effort = env::var("DOCXIOM_EFFORT").ok();
    let model_name = format!(
        "{}, effort: {}",
        model.as_deref().unwrap_or("provider default"),
        effort.as_deref().unwrap_or("provider default")
    );
    let parent = root.join("target/evaluation");
    fs::create_dir_all(&parent).unwrap();
    // A new directory per run keeps earlier results for comparison.
    let output = tempfile::Builder::new()
        .prefix("run-")
        .tempdir_in(parent)
        .unwrap()
        .keep();
    let mut rows = Vec::new();
    let mut cases = scenarios();
    cases.retain(|(name, _)| only.as_ref().is_none_or(|wanted| wanted == name));
    let count = cases.len();
    println!("\n  Model: {model_name}");
    for (i, (name, case)) in cases.into_iter().enumerate() {
        println!("  {} {name}…", paint(DIM, &format!("[{}/{count}]", i + 1)));
        let f = Fixture::new(&name, case);
        let mut config = sandbox::config(&f.temp.path().join("root"));
        config.agent = Some(AgentConfig {
            script: script.clone(),
            model: model.clone(),
            effort: effort.clone(),
            ..AgentConfig::default()
        });
        rows.push(measure(&f, &name, &config, &output));
        // Save after each scenario so an interruption keeps what was already paid.
        let results = format!("Model: {model_name}\n\n{}", table(&rows));
        fs::write(output.join("results.md"), results).unwrap();
        // Without tokens or a session, every other scenario would fail too.
        if rows
            .last()
            .unwrap()
            .failure
            .as_deref()
            .is_some_and(|code| code.starts_with("AGENT"))
        {
            println!("The agent failed, so the remaining scenarios were skipped.");
            break;
        }
    }
    assert!(
        !rows.is_empty(),
        "DOCXIOM_SCENARIO does not match any scenario"
    );
    println!(
        "{}
  Review the edits in {}
",
        report(&rows),
        output.display()
    );
    assert!(
        rows.iter().all(|r| r.failure.is_none()),
        "some proposals were rejected"
    );
}
