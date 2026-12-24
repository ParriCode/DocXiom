//! Terminal presentation for CLI results. Keep machine output free of decoration.
use crate::{
    analysis::{BaseOrigin, ScanReport},
    config::DocxiomConfig,
    state::State,
    workflow::{Integration, NoteAction, Review},
};
use std::{
    env,
    io::{self, IsTerminal},
};

/// Return whether stdout is a terminal suitable for human-readable output.
pub fn interactive() -> bool {
    io::stdout().is_terminal()
}

/// Allow ANSI colors only for a terminal when NO_COLOR is unset and TERM is not dumb.
pub fn color_enabled(stream: &impl IsTerminal) -> bool {
    stream.is_terminal()
        && env::var_os("NO_COLOR").is_none()
        && env::var("TERM").as_deref() != Ok("dumb")
}

fn paint(code: &str, text: &str) -> String {
    if color_enabled(&io::stdout()) {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.to_owned()
    }
}

/// Escape control characters from repository data before terminal display.
pub fn safe(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_control() {
                c.escape_default().to_string()
            } else {
                c.to_string()
            }
        })
        .collect()
}

/// Format a trusted heading using the color policy for stdout.
pub fn heading(text: &str) -> String {
    format!("{}  /  {}", paint("1;36", "DocXiom"), paint("1", text))
}

pub(super) fn repositories(config: &DocxiomConfig) -> String {
    let mut rows = vec![
        heading("Repositories"),
        String::new(),
        paint("1;36", "Knowledge base"),
    ];
    rows.push(match &config.git_knowledge_database {
        Some(path) => format!("  {}", safe(&path.display().to_string())),
        None => "  Select one with DocXiom set <PATH>".into(),
    });
    rows.push(format!(
        "\n{}  {}",
        paint("1;36", "Sources"),
        config.git_repositories.len()
    ));
    if config.git_repositories.is_empty() {
        rows.push("  Register one with DocXiom add <PATH>".into());
    }
    for repo in &config.git_repositories {
        rows.push(format!(
            "  {}  {}",
            paint("1", &safe(&repo.name)),
            safe(&repo.path.display().to_string())
        ));
    }
    rows.join("\n")
}

pub(super) fn progress(path: &std::path::Path, state: &State) -> String {
    let mut rows = vec![
        heading("Progress"),
        format!("  Location  {}", safe(&path.display().to_string())),
    ];
    if state.sources().is_empty() {
        rows.push("  No processed commits recorded.".into());
    }
    for entry in state.sources() {
        rows.push(format!(
            "\n  {}  ·  {}\n  {}",
            paint("1", &safe(&entry.repository.display().to_string())),
            safe(&entry.branch),
            entry.last_processed_commit
        ));
    }
    rows.join("\n")
}

/// Render ranked evidence for the terminal without writing to stdout.
pub fn report(scan: &ScanReport) -> String {
    let mut rows = vec![
        heading("Scan"),
        format!(
            "Knowledge base  {:.10}    Sources  {}",
            scan.knowledge_commit,
            scan.sources.len()
        ),
    ];
    for source in &scan.sources {
        let branch = source.branch.as_deref().unwrap_or("detached HEAD");
        rows.push(format!(
            "\n{}  ·  {}  ·  {:.10} → {:.10}  ·  {}",
            paint("1;36", &safe(&source.repository)),
            safe(branch),
            source.base.as_deref().unwrap_or("empty tree"),
            source.tip,
            match source.base_origin {
                BaseOrigin::Since => "from --since",
                BaseOrigin::LastProcessed => "since last processed commit",
                BaseOrigin::FirstParent => "latest commit only",
            }
        ));
        if source.files.is_empty() {
            rows.push("  No committed changes.".into());
            continue;
        }
        rows.push(format!(
            "  Files  {}  ·  Changed lines  {}  ·  Related notes  {}",
            source.files.len(),
            source.changes.len() + source.omitted_lines,
            source.documents.len() + source.omitted_documents
        ));
        let mut lines = source.changes.iter().peekable();
        for (index, path) in source.files.iter().enumerate() {
            rows.push(format!(
                "\n  {}",
                paint("1", &safe(&path.display().to_string()))
            ));
            while let Some(line) = lines.next_if(|line| line.file == index + 1) {
                let code = if line.op == '+' { "32" } else { "31" };
                rows.push(paint(
                    code,
                    &format!("    {} {:>4}  {}", line.op, line.line, safe(&line.text)),
                ));
            }
        }
        if source.omitted_lines > 0 {
            rows.push(format!("  … {} more changed lines", source.omitted_lines));
        }
        rows.push(format!("\n  {}", paint("1;36", "Related notes")));
        if source.documents.is_empty() {
            rows.push("  No matching notes.".into());
        }
        for note in &source.documents {
            rows.push(format!(
                "  {:>3} pts  {}",
                note.weight,
                paint("1", &safe(&note.document))
            ));
            if !note.references.is_empty() {
                rows.push(format!("           {}", safe(&note.references)));
            }
            if !note.via.is_empty() {
                rows.push(format!("           via {}", safe(&note.via)));
            }
        }
        if source.omitted_documents > 0 {
            rows.push(format!("  … {} more notes", source.omitted_documents));
        }
    }
    rows.join("\n")
}

/// Emit one ErrXiom diagnostic on stderr with per-command verbosity.
pub fn emit(report: errxiom::Diagnosis, verbose: bool) {
    // ErrXiom verbose mode also enables raw Display text, which can include private paths.
    let report = report.verbose(verbose).source_visible(false);
    tracing::error!("{}", report.error_label_visible(false));
}

/// Render measurements, token usage and the agent response, in that order.
pub fn review(review: Option<&Review>) -> String {
    let text = match review {
        None => "No committed changes to review.".to_owned(),
        Some(Review { text, metrics }) => {
            let mut parts = vec![review_metrics(metrics)];
            parts.extend(metrics.usage.as_ref().map(agent_usage));
            parts.push(text.clone());
            parts.join("\n\n")
        }
    };
    if !interactive() {
        return text;
    }
    let lines: Vec<_> = text.trim_end().lines().map(safe).collect();
    format!("{}\n\n{}", heading("Agent review"), lines.join("\n"))
}

/// Render the decision for every note, its cost and the next step.
pub fn integration(result: &Integration) -> String {
    let proposal = &result.proposal;
    let mut rows = vec![heading("Integration")];
    for decision in &proposal.decisions {
        let (mark, code) = match decision.action {
            NoteAction::Create => ("created  ", "32"),
            NoteAction::Delete => ("deleted  ", "31"),
            NoteAction::Update => ("updated  ", "32"),
            NoteAction::Keep => ("unchanged", "2"),
        };
        rows.push(format!(
            "\n  {}  {}\n             {}",
            paint(code, mark),
            paint("1", &safe(&decision.note.display().to_string())),
            safe(&decision.reason)
        ));
    }
    if proposal.metrics.is_none() {
        rows.push("\n  No notes needed the agent.".into());
    }
    if let Some(usage) = proposal.metrics.as_ref().and_then(|m| m.usage.as_ref()) {
        rows.push(format!("\n{}", agent_usage(usage)));
    }
    rows.push(match &result.commit {
        Some(commit) => format!(
            "\nCommitted {commit:.10} on integrate. Your branch is unchanged.\nIn the knowledge base, review with git diff HEAD...integrate and accept with git merge integrate."
        ),
        None => "\nNo documentation changes were needed. Progress saved.".into(),
    });
    if proposal.decisions.iter().any(|d| d.review) {
        rows.push("\nNeeds review".into());
        for d in proposal.decisions.iter().filter(|d| d.review) {
            rows.push(format!(
                "  {} — {}",
                safe(&d.note.display().to_string()),
                safe(&d.reason)
            ));
        }
    }
    rows.join("\n")
}

/// Render provider-reported token counts before the review in both terminals and pipes.
fn agent_usage(usage: &crate::agent::AgentUsage) -> String {
    let cached = usage
        .cached_input_tokens
        .map_or_else(|| "Unavailable".into(), |n| n.to_string());
    let uncached = usage
        .cached_input_tokens
        .and_then(|n| usage.input_tokens.checked_sub(n))
        .map_or_else(|| "Unavailable".into(), |n| n.to_string());
    format!(
        "| Tokens | Count |\n| --- | ---: |\n| Input | {} |\n| Output | {} |\n| Cached input (included above) | {cached} |\n| Uncached input | {uncached} |",
        usage.input_tokens, usage.output_tokens
    )
}

/// Show local context sizes and measured time independently of token cache usage.
fn review_metrics(metrics: &crate::metrics::ReviewMetrics) -> String {
    let prompt = metrics
        .prompt_bytes
        .map_or_else(|| "Unavailable".into(), |n| n.to_string());
    let tools = metrics
        .activity
        .tool_calls
        .map_or_else(|| "Unavailable".into(), |n| n.to_string());
    let model = match (&metrics.activity.model, &metrics.configured_model) {
        (Some(reported), _) => reported.clone(),
        (None, Some(requested)) => format!("{requested} (requested)"),
        (None, None) => "Unavailable".into(),
    };
    format!(
        "| Measurement | Value |\n| --- | ---: |\n| Model | {model} |\n| Prompt bytes | {prompt} |\n| TOON bytes (included above) | {} |\n| Selected note bytes (separate) | {} |\n| Selected notes | {} |\n| Candidate matches across sources | {} |\n| Tool executions | {tools} |\n| Total milliseconds | {} |",
        metrics.evidence_bytes,
        metrics.note_bytes,
        metrics.selected_notes,
        metrics.candidate_matches,
        metrics.total_ms
    )
}
