//! Local review measurements. Records contain counts and commit IDs, never note text or prompts.
use crate::{
    agent::{AgentActivity, AgentConfig, AgentUsage, Task},
    analysis::ScanReport,
};
use serde::Serialize;
use std::{
    io::{self, Write},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

/// One source comparison pinned to immutable commits.
#[derive(Serialize)]
pub struct Revision {
    /// Comparison commit, absent for an initial commit.
    pub base: Option<String>,
    /// Inspected source commit.
    pub tip: String,
}

/// Human-supplied counts against a known reference case. Unknown assessments stay absent.
#[derive(Debug, Serialize)]
pub struct Evaluation {
    /// Relevant selected notes, or verified findings for result assessment.
    pub true_positives: u64,
    /// Irrelevant selected notes, or false findings for result assessment.
    pub false_positives: u64,
    /// Relevant omitted notes, or missed findings for result assessment.
    pub false_negatives: u64,
}

impl Evaluation {
    /// Fraction of selections that are relevant. Undefined when nothing was selected.
    pub fn precision(&self) -> Option<f64> {
        let total = u128::from(self.true_positives) + u128::from(self.false_positives);
        (total != 0).then(|| self.true_positives as f64 / total as f64)
    }

    /// Fraction of relevant items found. Undefined when the reference has none.
    pub fn recall(&self) -> Option<f64> {
        let total = u128::from(self.true_positives) + u128::from(self.false_negatives);
        (total != 0).then(|| self.true_positives as f64 / total as f64)
    }
}

/// Versioned measurements for one attempted agent review or edit, including unsuccessful attempts.
#[derive(Serialize)]
pub struct ReviewMetrics {
    /// Record format version.
    pub schema_version: u8,
    /// Whether the agent reviewed or edited the notes.
    pub task: Task,
    /// DocXiom build version.
    pub docxiom_version: &'static str,
    /// Wall-clock record creation time as milliseconds since Unix epoch, if available.
    pub recorded_unix_ms: Option<u128>,
    /// Immutable documentation revision.
    pub knowledge_commit: String,
    /// Source revisions in configuration order.
    pub sources: Vec<Revision>,
    /// Whether review and explicit workspace cleanup both succeeded.
    pub succeeded: bool,
    /// Complete preparation, execution and cleanup time.
    pub total_ms: u128,
    /// Agent subprocess time when execution succeeded.
    pub agent_ms: Option<u128>,
    /// Model requested in the settings, absent when the provider chose it.
    /// Compare it with `activity.model`, which only the provider can confirm.
    pub configured_model: Option<String>,
    /// Reasoning effort requested in the settings, absent when the provider chose it.
    pub configured_effort: Option<String>,
    /// Configured agent deadline in seconds.
    pub timeout_seconds: u64,
    /// Serialized evidence bytes, a subset of the full prompt.
    pub evidence_bytes: usize,
    /// Full prompt bytes on successful agent execution. Not a token estimate.
    pub prompt_bytes: Option<usize>,
    /// Unique notes copied into the review workspace.
    pub selected_notes: usize,
    /// UTF-8 bytes in the selected notes, included in the prompt for edits.
    pub note_bytes: usize,
    /// Sum of candidate counts per source. A note can occur in several sources.
    pub candidate_matches: usize,
    /// Tokens explicitly reported by the provider.
    pub usage: Option<AgentUsage>,
    /// Observable model and tool activity. Unknown values stay absent.
    pub activity: AgentActivity,
    /// Selection quality requires a reference set and human assessment.
    pub selection_evaluation: Option<Evaluation>,
    /// Review quality requires expected findings and human assessment.
    pub review_evaluation: Option<Evaluation>,
}

impl ReviewMetrics {
    pub(crate) fn new(
        task: Task,
        report: &ScanReport,
        evidence_bytes: usize,
        settings: &AgentConfig,
    ) -> Self {
        Self {
            schema_version: 2,
            task,
            docxiom_version: env!("CARGO_PKG_VERSION"),
            recorded_unix_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .ok()
                .map(|d| d.as_millis()),
            knowledge_commit: report.knowledge_commit.clone(),
            sources: report
                .sources
                .iter()
                .map(|s| Revision {
                    base: s.base.clone(),
                    tip: s.tip.clone(),
                })
                .collect(),
            succeeded: false,
            total_ms: 0,
            agent_ms: None,
            configured_model: settings.model.clone(),
            configured_effort: settings.effort.clone(),
            timeout_seconds: settings.timeout,
            evidence_bytes,
            prompt_bytes: None,
            selected_notes: 0,
            note_bytes: 0,
            candidate_matches: report
                .sources
                .iter()
                .map(|s| s.documents.len() + s.omitted_documents)
                .sum(),
            usage: None,
            activity: AgentActivity::default(),
            selection_evaluation: None,
            review_evaluation: None,
        }
    }

    /// Atomically publish a JSON record in the supplied directory, owner-only on Unix.
    ///
    /// # Errors
    /// Returns I/O or serialization failures. An unpublished temporary file is removed on drop.
    pub fn save(&self, directory: &Path) -> io::Result<()> {
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.recursive(true).create(directory)?;
        let mut file = tempfile::Builder::new()
            .prefix("review-")
            .suffix(".json")
            .tempfile_in(directory)?;
        serde_json::to_writer_pretty(file.as_file_mut(), self).map_err(io::Error::other)?;
        file.write_all(b"\n")?;
        file.as_file().sync_all()?;
        // Tempfile creates unpredictable names and owner-only permissions.
        let destination = file.path().with_extension("metrics.json");
        file.persist_noclobber(destination).map_err(|e| e.error)?;
        Ok(())
    }
}
