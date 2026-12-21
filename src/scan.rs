//! Read-only scan and warning-only integration previews.
use docxiom::{analysis, args::ScanArgs, config::DocxiomConfig};
use std::{io, path::Path};
use tracing::warn;

/// Choose a terminal report or machine-readable output. Only --agent runs a script.
pub(super) fn scan(args: ScanArgs) -> io::Result<String> {
    let since = args.since.as_deref();
    let config = DocxiomConfig::read_existing(Path::new(".docxiom/config.toml"))?;
    if args.pretty || (!args.toon && !args.agent && crate::console::interactive()) {
        return Ok(crate::console::report(&analysis::report(&config, since)?));
    }
    if args.agent {
        #[cfg(unix)]
        {
            if crate::console::interactive() {
                tracing::info!("Preparing agent review…");
            }
            let response = analysis::review(&config, since)?;
            return Ok(if crate::console::interactive() {
                format!(
                    "{}\n\n{}",
                    crate::console::heading("Agent review"),
                    response
                        .trim_end()
                        .lines()
                        .map(crate::console::safe)
                        .collect::<Vec<_>>()
                        .join("\n")
                )
            } else {
                response
            });
        }
        #[cfg(not(unix))]
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "agent review requires Unix",
        ));
    }
    analysis::scan(&config, since)
}

fn preview_scan() {
    warn!("scan skipped in workflow preview");
    inspect_knowledge_base();
    inspect_sources();
    detect_discrepancies();
}

/// Select the documentation snapshot for this pass.
fn inspect_knowledge_base() {
    warn!("inspect_knowledge_base is not implemented yet");
    warn!("git::repository_root skipped in workflow preview");
    warn!("git::pending_commits skipped in workflow preview");
}

/// Collect evidence from committed source revisions only.
fn inspect_sources() {
    warn!("inspect_sources is not implemented yet");
    warn!("git::repository_root skipped in workflow preview");
    warn!("git::changed_files skipped in workflow preview");
    warn!("git::committed_diff skipped in workflow preview");
}

/// Identify documentation gaps independently of whether a Git diff exists.
fn detect_discrepancies() {
    warn!("detect_discrepancies is not implemented yet");
}

/// Trace one integration. The future workflow must stop on any failure
/// and block merging if the second scan still reports discrepancies.
pub(super) fn integrate() {
    warn!("integrate is not implemented yet");
    warn!("git::create_branch skipped in workflow preview");
    warn!("git::create_worktree skipped in workflow preview");
    warn!("git::repository_status skipped in workflow preview");
    preview_scan();
    update_documentation();
    warn!("git::commit_changes skipped in workflow preview");
    preview_scan();
    warn!("git::recheck_revisions skipped in workflow preview");
    warn!("git::merge_into_integrate skipped in workflow preview");
}

/// Apply agent edits to the isolated documentation candidate.
fn update_documentation() {
    warn!("update_documentation is not implemented yet");
}

/// Trace one cycle of the future configurable integration schedule.
pub(super) fn run() {
    warn!("run is not implemented yet");
    integrate();
}
