//! Send a finished report to the configured agent through a temporary workspace.

use crate::{
    Result,
    agent::{self, AgentConfig},
    analysis,
    config::DocxiomConfig,
    error::{AgentError, Operation, with_secondary},
    metrics::ReviewMetrics,
};
use std::{collections::BTreeMap, path::Path, time::Instant};

/// A completed agent review.
pub struct Review {
    /// Agent response, unmodified.
    pub text: String,
    /// Measurements, including token usage when the provider reported it.
    pub metrics: ReviewMetrics,
}

/// Review one scan with the configured Unix script.
///
/// The script receives TOON and temporary copies of ranked notes from the
/// same committed snapshot. Only invoke scripts trusted by the user. Returns
/// `None` without launching it when no source has changed files.
///
/// Every attempt saves metrics beside the configuration. A failed save emits
/// a warning and leaves the review available.
///
/// # Errors
/// Propagates scan, workspace, serialization and agent failures.
pub fn review(config: &DocxiomConfig, since: Option<&str>) -> Result<Option<Review>> {
    if cfg!(not(unix)) {
        return Err(AgentError::Unsupported.into());
    }
    let settings = config
        .agent
        .as_ref()
        .filter(|a| !a.script.as_os_str().is_empty())
        .ok_or(AgentError::MissingScript)?;
    let started = Instant::now();
    let (knowledge, report) = analysis::run(config, since)?;
    if report.sources.iter().all(|source| source.files.is_empty()) {
        return Ok(None);
    }
    let toon = analysis::encode(&report)?;
    let notes = analysis::selected_notes(&knowledge, &report)?;
    let mut metrics = ReviewMetrics::new(&report, toon.len(), settings.timeout);
    metrics.selected_notes = notes.len();
    metrics.note_bytes = notes.iter().map(|(_, text)| text.len()).sum();

    let workspace = tempfile::tempdir().map_err(|e| Operation::Workspace.failed(e))?;
    let result = write_workspace(workspace.path(), &notes)
        .and_then(|()| consult(settings, workspace.path(), &toon, &mut metrics));
    // Drop cannot report whether private note copies were removed.
    let result = match (result, workspace.close()) {
        (result, Ok(())) => result,
        (Ok(_), Err(e)) => Err(Operation::Cleanup.failed(e)),
        (Err(e), Err(cleanup)) => Err(with_secondary(e, "cannot remove review workspace", cleanup)),
    };
    metrics.total_ms = started.elapsed().as_millis();
    metrics.succeeded = result.is_ok();
    if metrics.save(&config.metrics_path()).is_err() {
        tracing::warn!(
            "Review metrics could not be saved. Check write access and available storage in .docxiom/metrics; the review result is unaffected."
        );
    }
    result.map(|text| Some(Review { text, metrics }))
}

/// Run the agent and record what it reported, even when the review is empty.
fn consult(
    settings: &AgentConfig,
    workspace: &Path,
    toon: &str,
    metrics: &mut ReviewMetrics,
) -> Result<String> {
    let response = agent::execute(settings, workspace, toon)?;
    metrics.prompt_bytes = Some(response.prompt_bytes);
    metrics.agent_ms = Some(response.duration.as_millis());
    metrics.activity = response.activity;
    metrics.usage = response.usage;
    if response.output.trim().is_empty() {
        return Err(AgentError::EmptyReview.into());
    }
    Ok(response.output)
}

/// Copy the selected notes and map their generated names to original paths.
fn write_workspace(dir: &Path, notes: &[(&Path, &str)]) -> Result<()> {
    let write = |name: &str, text: &str| {
        std::fs::write(dir.join(name), text).map_err(|e| Operation::Workspace.failed(e))
    };
    // Generated names keep a selected AGENTS.md out of policy discovery.
    let mut index = BTreeMap::new();
    for (i, (path, text)) in notes.iter().enumerate() {
        let name = format!("note-{}.md", i + 1);
        write(&name, text)?;
        index.insert(name, path);
    }
    write("index.toon", &analysis::encode(&index)?)
}
