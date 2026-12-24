//! Collect committed evidence and rank Markdown notes for review.
//! Repository text is untrusted data. A match does not establish a discrepancy.
//!
//! This file is the main sequence. Each scan runs three phases in order, and
//! each phase uses only what the earlier ones produced.
//!
//! | Phase | Calls | Why | Result |
//! | --- | --- | --- | --- |
//! | Load | `load`, `patch` | Pin commits and read all inputs once | `Inputs` |
//! | Analyze | `references`, `search`, `links` | Find notes related to each change | `Findings` |
//! | Synthesize | `synthesis` | Score, order and shorten the evidence | [`ScanReport`] |
//!
//! Agent reviews live in [`crate::workflow`] and consume the finished report.
//! `docs/analysis.md` contains the sequence diagram and the ranking rules.

mod links;
mod load;
mod model;
mod patch;
mod references;
mod search;
mod synthesis;

pub use load::load_knowledge_base;
pub(crate) use load::{frontmatter_fields, required_vault};
pub(crate) use model::Detail;
pub use model::{AnalysisReport, BaseOrigin, Change, DocumentMatch, KnowledgeBase, ScanReport};
pub use references::{Reference, extract_references};
pub(crate) use synthesis::{encode, selected_notes};

use crate::{
    Result,
    config::{DocxiomConfig, Repository},
    state::State,
};
use model::{Findings, Inputs, SourceChanges};

/// Encode ranked evidence as a single TOON payload without calling an agent.
/// Without `since`, saved progress selects each base. The state is never written.
///
/// # Errors
/// Returns an error for incomplete configuration, unreadable snapshots or
/// a serialization failure. No partial payload is returned.
pub fn scan(config: &DocxiomConfig, since: Option<&str>) -> Result<String> {
    encode(&report(config, since)?)
}

/// Collect structured evidence for display without serializing it.
///
/// # Errors
/// Returns configuration or snapshot errors as described in [`scan`].
pub fn report(config: &DocxiomConfig, since: Option<&str>) -> Result<ScanReport> {
    run(config, since, Detail::Summary).map(|(_, report)| report)
}

impl KnowledgeBase {
    /// All regular Markdown notes from the pinned snapshot, including unranked notes.
    pub(crate) fn notes(&self) -> impl Iterator<Item = (&std::path::Path, &str)> {
        self.records.iter().map(|r| {
            (
                r.path.as_path(),
                r.raw_content
                    .as_deref()
                    .expect("load_knowledge_base stores every committed blob in raw_content"),
            )
        })
    }
}

/// Run the three phases. The vault is returned because a review copies its notes.
pub(crate) fn run(
    config: &DocxiomConfig,
    since: Option<&str>,
    detail: Detail,
) -> Result<(KnowledgeBase, ScanReport)> {
    // 1. Load: a failure here stops the scan before any analysis.
    let Inputs { knowledge, sources } = load::inputs(config, since)?;

    // 2. Analyze: work in memory, without Git, files or failures.
    let findings = sources
        .iter()
        .map(|source| analyze(&knowledge, source))
        .collect();

    // 3. Synthesize: keep the strongest evidence and count the rest.
    let report = synthesis::scan_report(&knowledge, sources, findings, detail);
    Ok((knowledge, report))
}

/// Relate one source to the vault using its complete, untrimmed changes.
fn analyze(knowledge: &KnowledgeBase, source: &SourceChanges) -> Findings {
    // Decide what to search for: changed identifiers and replaced values.
    let references = extract_references(&source.changes);
    // Find the notes that mention those terms or the changed files.
    let mut found = search::find_related_documents(knowledge, &source.files, &references);
    // Add direct neighbors, which may need the same update without naming it.
    links::analyze_links(knowledge, &mut found);
    found
}

/// Rank notes for one source against the given vault.
///
/// Compare HEAD with `since` when supplied, otherwise with the last processed
/// commit of the current branch. Without saved progress or on a detached HEAD,
/// use the first parent, or the empty tree for the first commit.
///
/// # Errors
/// Returns [`crate::error::StateError::Diverged`] if saved progress is no longer
/// an ancestor of HEAD.
/// Returns an error if Git cannot read the requested revisions or patch.
/// Non-UTF-8 filenames and text patches return [`std::io::ErrorKind::InvalidData`].
pub fn build_report(
    knowledge: &KnowledgeBase,
    repo: &Repository,
    since: Option<&str>,
    state: &State,
) -> Result<AnalysisReport> {
    let source = load::source_changes(repo, since, state)?;
    let found = analyze(knowledge, &source);
    Ok(synthesis::source_report(source, found, Detail::Summary))
}
