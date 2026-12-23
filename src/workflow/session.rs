//! Run one agent task in a temporary workspace and record its cost.

use crate::{
    Result,
    agent::{self, AgentConfig, AgentResult, Task},
    analysis::{self, Detail, KnowledgeBase, ScanReport},
    config::DocxiomConfig,
    error::{AgentError, EditError, Operation, with_secondary},
    metrics::ReviewMetrics,
};
use std::{collections::BTreeMap, path::Path, time::Instant};

/// Evidence limit for edits, which receive complete changes.
const MAX_EDIT_EVIDENCE: usize = 256 * 1024;

/// Workspace state after the agent exits, before the directory is removed.
pub(super) struct Session<'a> {
    pub(super) workspace: &'a Path,
    pub(super) knowledge: &'a KnowledgeBase,
    /// Original path and text. Position `i` is the copy named by [`copy_name`]`(i)`.
    pub(super) notes: &'a [(&'a Path, &'a str)],
    /// Agent response text.
    pub(super) output: String,
}

/// Name of a copy. Generated names keep a selected AGENTS.md out of policy discovery.
pub(super) fn copy_name(index: usize) -> String {
    format!("note-{}.md", index + 1)
}

/// Analyze, run the agent and let `finish` read the workspace.
///
/// Returns `None` without starting the agent when no source has changed files,
/// or when an edit has no candidate notes. Every attempt saves metrics beside
/// the configuration. A failed save only emits a warning.
pub(super) fn run<T>(
    config: &DocxiomConfig,
    since: Option<&str>,
    task: Task,
    finish: impl FnOnce(Session) -> Result<T>,
) -> Result<Option<(T, ScanReport, ReviewMetrics)>> {
    if cfg!(not(unix)) {
        return Err(AgentError::Unsupported.into());
    }
    let settings = config
        .agent
        .as_ref()
        .filter(|a| !a.script.as_os_str().is_empty())
        .ok_or(AgentError::MissingScript)?;
    let started = Instant::now();
    let detail = match task {
        Task::Review => Detail::Summary,
        Task::Edit => Detail::Complete,
    };
    let (knowledge, report) = analysis::run(config, since, detail)?;
    let notes = analysis::selected_notes(&knowledge, &report)?;
    if report.sources.iter().all(|source| source.files.is_empty())
        || (task == Task::Edit && notes.is_empty())
    {
        return Ok(None);
    }
    let toon = analysis::encode(&report)?;
    if task == Task::Edit && toon.len() > MAX_EDIT_EVIDENCE {
        return Err(EditError::TooLarge(toon.len()).into());
    }
    let mut metrics = ReviewMetrics::new(task, &report, toon.len(), settings.timeout);
    metrics.selected_notes = notes.len();
    metrics.note_bytes = notes.iter().map(|(_, text)| text.len()).sum();

    let workspace = tempfile::tempdir().map_err(|e| Operation::Workspace.failed(e))?;
    let result = write_workspace(workspace.path(), &notes)
        .and_then(|()| consult(settings, task, workspace.path(), &toon, &mut metrics))
        .and_then(|output| {
            finish(Session {
                workspace: workspace.path(),
                knowledge: &knowledge,
                notes: &notes,
                output,
            })
        });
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
    result.map(|value| Some((value, report, metrics)))
}

/// Run the agent and record what it reported, even if its result is rejected later.
fn consult(
    settings: &AgentConfig,
    task: Task,
    workspace: &Path,
    toon: &str,
    metrics: &mut ReviewMetrics,
) -> Result<String> {
    let AgentResult {
        output,
        duration,
        usage,
        prompt_bytes,
        activity,
    } = agent::execute(settings, task, workspace, toon)?;
    metrics.prompt_bytes = Some(prompt_bytes);
    metrics.agent_ms = Some(duration.as_millis());
    metrics.activity = activity;
    metrics.usage = usage;
    Ok(output)
}

/// Copy the selected notes and map their generated names to original paths.
fn write_workspace(dir: &Path, notes: &[(&Path, &str)]) -> Result<()> {
    let write = |name: &str, text: &str| {
        std::fs::write(dir.join(name), text).map_err(|e| Operation::Workspace.failed(e))
    };
    let mut index = BTreeMap::new();
    for (i, (path, text)) in notes.iter().enumerate() {
        let name = copy_name(i);
        write(&name, text)?;
        index.insert(name, path);
    }
    write("index.toon", &analysis::encode(&index)?)
}
