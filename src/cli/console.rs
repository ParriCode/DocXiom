//! Terminal presentation for CLI results. Keep machine output free of decoration.
use crate::{analysis::ScanReport, config::DocxiomConfig};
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
            "\n{}  ·  {}  ·  {:.10} → {:.10}",
            paint("1;36", &safe(&source.repository)),
            safe(branch),
            source.base.as_deref().unwrap_or("empty tree"),
            source.tip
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
