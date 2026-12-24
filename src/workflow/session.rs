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

/// Analyze, run the agent and let `finish` validate the response.
///
/// Always returns the report. Skips the agent and its result when no source has changed files. Every attempt saves metrics beside
/// the configuration. A failed save only emits a warning.
pub(super) fn run<T>(
    config: &DocxiomConfig,
    since: Option<&str>,
    task: Task,
    finish: impl FnOnce(Session) -> Result<T>,
) -> Result<(ScanReport, Option<(T, ReviewMetrics)>)> {
    if cfg!(not(unix)) {
        return Err(AgentError::Unsupported.into());
    }
    let settings = config.agent_settings()?;
    let started = Instant::now();
    let detail = match task {
        Task::Review => Detail::Summary,
        Task::Edit => Detail::Complete,
    };
    let (knowledge, report) = analysis::run(config, since, detail)?;
    let notes = analysis::selected_notes(&knowledge, &report)?;
    if report.sources.iter().all(|source| source.files.is_empty()) {
        return Ok((report, None));
    }
    let mut toon = analysis::encode(&report)?;
    if task == Task::Edit {
        let paths: Vec<_> = knowledge.notes().map(|(path, _)| path).collect();
        toon.push_str("\n\nExisting note paths (inventory only)\n");
        toon.push_str(&analysis::encode(&paths)?);
    }
    if task == Task::Edit && toon.len() > MAX_EDIT_EVIDENCE {
        return Err(EditError::TooLarge(toon.len()).into());
    }
    let mut metrics = ReviewMetrics::new(task, &report, toon.len(), settings);
    metrics.selected_notes = notes.len();
    metrics.note_bytes = notes.iter().map(|(_, text)| text.len()).sum();

    let workspace = tempfile::tempdir().map_err(|e| Operation::Workspace.failed(e))?;
    let result = match task {
        Task::Review => write_workspace(workspace.path(), &notes),
        Task::Edit => {
            for (i, (path, text)) in notes.iter().enumerate() {
                toon.push_str(&format!(
                    "\n\nMarkdown {} {:?} ({} bytes)\n",
                    copy_name(i),
                    path,
                    text.len()
                ));
                toon.push_str(text);
            }
            Ok(())
        }
    }
    .and_then(|()| consult(settings, task, workspace.path(), &toon, &mut metrics))
    .and_then(|output| {
        finish(Session {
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
    result.map(|value| (report, Some((value, metrics))))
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
