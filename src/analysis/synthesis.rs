//! Score, order and shorten findings to build the public report.

use super::model::{
    AnalysisReport, Change, Detail, DocumentMatch, Evidence, Findings, KnowledgeBase, ScanReport,
    SourceChanges,
};
use crate::{Result, error::AnalysisError};
use serde::Serialize;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

const MAX_DOCUMENTS: usize = 12;
const MAX_LINES: usize = 40;
const MAX_LINE_CHARS: usize = 160;

/// Score all evidence before selecting references for display.
fn to_match(path: PathBuf, evidence: Evidence) -> DocumentMatch {
    let Evidence { hits, via } = evidence;
    let weight = hits.values().map(|(_, w)| w).sum::<usize>() + via.len().min(2);
    let mut hits: Vec<_> = hits.into_iter().collect();
    hits.sort_by_key(|(_, (_, w))| std::cmp::Reverse(*w));
    let references: Vec<_> = hits
        .into_iter()
        .take(6)
        .map(|(term, (line, _))| format!("{term}@{line}"))
        .collect();

    DocumentMatch {
        document: path.display().to_string(),
        weight,
        references: references.join(" "),
        via: via.into_iter().take(2).collect::<Vec<_>>().join(" | "),
    }
}

/// Shorten displayed lines and return the number of omitted lines.
fn trim_changes(changes: &mut Vec<Change>) -> usize {
    let omitted = changes.len().saturating_sub(MAX_LINES);
    changes.truncate(MAX_LINES);
    for change in changes {
        if change.text.chars().nth(MAX_LINE_CHARS).is_some() {
            change.text = change
                .text
                .chars()
                .take(MAX_LINE_CHARS - 1)
                .chain(['…'])
                .collect();
        }
    }
    omitted
}

/// Rank the findings of one source and count what the report leaves out.
pub(super) fn source_report(
    source: SourceChanges,
    found: Findings,
    detail: Detail,
) -> AnalysisReport {
    let mut documents: Vec<_> = found
        .into_iter()
        .map(|(path, evidence)| to_match(path, evidence))
        .collect();
    // Stable sorting keeps path order between equal scores.
    documents.sort_by_key(|d| std::cmp::Reverse(d.weight));
    let mut changes = source.changes;
    let (omitted_documents, omitted_lines) = match detail {
        Detail::Summary => {
            let omitted = documents.len().saturating_sub(MAX_DOCUMENTS);
            documents.truncate(MAX_DOCUMENTS);
            (omitted, trim_changes(&mut changes))
        }
        Detail::Complete => (0, 0),
    };
    AnalysisReport {
        repository: source.repository,
        root: source.root,
        branch: source.branch,
        base: source.base,
        base_origin: source.base_origin,
        tip: source.tip,
        files: source.files,
        changes,
        omitted_lines,
        documents,
        omitted_documents,
    }
}

/// Join source reports in configuration order with the pinned vault revision.
pub(super) fn scan_report(
    knowledge: &KnowledgeBase,
    sources: Vec<SourceChanges>,
    findings: Vec<Findings>,
    detail: Detail,
) -> ScanReport {
    ScanReport {
        knowledge_commit: knowledge.tip.clone(),
        sources: sources
            .into_iter()
            .zip(findings)
            .map(|(source, found)| source_report(source, found, detail))
            .collect(),
    }
}

/// Encode a report or workspace index as TOON.
pub(crate) fn encode(value: &impl Serialize) -> Result<String> {
    serde_toon::to_string(value).map_err(|e| AnalysisError::Toon(Box::new(e)).into())
}

/// Return the path and committed text of every ranked note once, in snapshot order.
pub(crate) fn selected_notes<'a>(
    knowledge: &'a KnowledgeBase,
    report: &ScanReport,
) -> Result<Vec<(&'a Path, &'a str)>> {
    let selected: BTreeSet<_> = report
        .sources
        .iter()
        .flat_map(|source| &source.documents)
        .map(|note| Path::new(&note.document))
        .collect();
    knowledge
        .records
        .iter()
        .filter(|note| selected.contains(note.path.as_path()))
        .map(|note| {
            let text = note.raw_content.as_deref();
            Ok((note.path.as_path(), text.ok_or(AnalysisError::MissingNote)?))
        })
        .collect()
}
