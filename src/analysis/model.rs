//! Data passed between phases. Types here hold values and never read, search or rank.
//!
//! Loading produces [`Inputs`], analysis produces [`Findings`] and synthesis
//! produces [`ScanReport`].

use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};
use vaultdb_core::{LinkGraph, Record};

/// How much evidence the report keeps. Ranking always uses everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Detail {
    /// The best notes and first lines, shortened for display and review.
    Summary,
    /// Every related note and changed line. Progress advances after an edit, so nothing may be left out.
    Complete,
}

/// Everything a scan needs. Later phases do not read Git or the filesystem.
pub(super) struct Inputs {
    pub(super) knowledge: KnowledgeBase,
    /// Sources in configuration order.
    pub(super) sources: Vec<SourceChanges>,
}

/// One pinned Markdown snapshot shared by all source comparisons.
pub struct KnowledgeBase {
    pub(super) tip: String,
    pub(super) records: Vec<Record>,
    pub(super) graph: LinkGraph,
}

/// Complete committed changes of one source, before shortening for display.
pub(super) struct SourceChanges {
    pub(super) repository: String,
    pub(super) root: PathBuf,
    pub(super) branch: Option<String>,
    pub(super) base: Option<String>,
    pub(super) base_origin: BaseOrigin,
    pub(super) tip: String,
    pub(super) files: Vec<PathBuf>,
    pub(super) changes: Vec<Change>,
}

/// Why one note was found.
#[derive(Default)]
pub(super) struct Evidence {
    /// Matched term or path, with its first line (0 is the title) and weight.
    pub(super) hits: BTreeMap<String, (usize, usize)>,
    /// Matched notes that link to this one or are linked from it.
    pub(super) via: BTreeSet<String>,
}

/// Evidence by note path for one source, unranked.
pub(super) type Findings = BTreeMap<PathBuf, Evidence>;

/// Evidence for one changed source line. Removed lines use the old numbering.
#[derive(Serialize)]
pub struct Change {
    /// One-based file index.
    pub file: usize,
    /// Added or removed line marker.
    pub op: char,
    /// Line in the corresponding revision.
    pub line: usize,
    /// Bounded source excerpt.
    pub text: String,
}

/// Ranked note with distinct term hits and direct graph neighbors.
#[derive(Serialize)]
pub struct DocumentMatch {
    /// Relative Markdown path.
    pub document: String,
    /// Relevance score.
    pub weight: usize,
    /// Term and line pairs.
    pub references: String,
    /// Direct matches linking this note.
    pub via: String,
}

/// Why a report starts at its base commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BaseOrigin {
    /// The caller supplied a revision, which takes precedence over saved progress.
    Since,
    /// The last commit integrated successfully on this branch.
    LastProcessed,
    /// No progress applies, so only the latest commit is compared.
    FirstParent,
}

/// A compact, deterministic comparison of one project's committed revisions.
#[derive(Serialize)]
pub struct AnalysisReport {
    /// Configured source name.
    pub repository: String,
    /// Canonical root for recording progress. Private, so never serialized.
    #[serde(skip)]
    pub root: PathBuf,
    /// Current branch, if attached.
    pub branch: Option<String>,
    /// Comparison commit, absent for an initial commit.
    pub base: Option<String>,
    /// How the comparison commit was chosen.
    pub base_origin: BaseOrigin,
    /// Analyzed commit.
    pub tip: String,
    /// Changed relative paths.
    pub files: Vec<PathBuf>,
    /// Selected changed lines.
    pub changes: Vec<Change>,
    /// Number of additional lines.
    pub omitted_lines: usize,
    /// Ranked related notes.
    pub documents: Vec<DocumentMatch>,
    /// Number of additional notes.
    pub omitted_documents: usize,
}

/// Committed evidence for all configured sources.
#[derive(Serialize)]
pub struct ScanReport {
    /// Pinned knowledge base revision.
    pub knowledge_commit: String,
    /// Reports in configuration order.
    pub sources: Vec<AnalysisReport>,
}
