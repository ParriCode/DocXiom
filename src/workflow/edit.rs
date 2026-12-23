//! Let the agent edit note copies and accept the result only if every check passes.
//!
//! The checks find structural damage. They cannot tell whether a new statement
//! is true, so a person still reviews the resulting diff.

use super::session::{self, Session, copy_name};
use crate::{
    Result,
    agent::Task,
    analysis::{ScanReport, adds_broken_link, frontmatter_fields},
    config::DocxiomConfig,
    error::{EditError, Operation, note_label},
    metrics::ReviewMetrics,
};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

const DECISIONS: &str = "decisions.json";

/// Accepted edits for one scan. Nothing has been written to the knowledge repository.
pub struct Proposal {
    /// One entry per candidate note, in snapshot order.
    pub decisions: Vec<Decision>,
    /// Evidence sent to the agent, with the revisions this proposal is based on.
    pub report: ScanReport,
    /// Measurements, including token usage when the provider reported it.
    pub metrics: ReviewMetrics,
}

/// The agent's conclusion about one note.
#[derive(Debug)]
pub struct Decision {
    /// Path relative to the knowledge repository.
    pub note: PathBuf,
    /// Complete new text, or `None` when the note stays as it is.
    pub text: Option<String>,
    /// Untrusted agent explanation. Escape it before display.
    pub reason: String,
}

/// Entry in the file written by the agent.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Declared {
    changed: bool,
    reason: String,
}

/// Ask the configured script to update the notes affected by one scan.
///
/// The agent receives every changed line and edits temporary copies. Returns
/// `None` without launching it when nothing changed or no note is related.
/// A proposal can also contain only unchanged notes.
///
/// # Errors
/// Returns [`EditError`] if the change is too large, a decision is missing or
/// false, files were added or removed, or an edit damages frontmatter or links.
/// One failed check discards the whole proposal. Scan, workspace and agent
/// failures are propagated.
pub fn propose_edits(config: &DocxiomConfig, since: Option<&str>) -> Result<Option<Proposal>> {
    let result = session::run(config, since, Task::Edit, |session| read_edits(&session))?;
    Ok(result.map(|(decisions, report, metrics)| Proposal {
        decisions,
        report,
        metrics,
    }))
}

fn read_edits(session: &Session) -> Result<Vec<Decision>> {
    check_files(session)?;
    let json =
        fs::read(session.workspace.join(DECISIONS)).map_err(|e| Operation::Workspace.failed(e))?;
    // The parser error can quote agent output, so keep only the category.
    let mut declared: BTreeMap<String, Declared> =
        serde_json::from_slice(&json).map_err(|_| EditError::Decisions)?;
    let mut decisions = Vec::new();
    for (i, &(note, original)) in session.notes.iter().enumerate() {
        let name = copy_name(i);
        let Declared { changed, reason } = declared
            .remove(&name)
            .filter(|d| !d.reason.trim().is_empty())
            .ok_or(EditError::Decisions)?;
        let bytes =
            fs::read(session.workspace.join(&name)).map_err(|e| Operation::Workspace.failed(e))?;
        let text = String::from_utf8(bytes).map_err(|_| EditError::Encoding(note_label(note)))?;
        if changed != (text != original) {
            return Err(EditError::Mismatch(note_label(note)).into());
        }
        if changed {
            check_note(session, note, original, &text)?;
        }
        decisions.push(Decision {
            note: note.to_owned(),
            text: changed.then_some(text),
            reason,
        });
    }
    if !declared.is_empty() {
        return Err(EditError::Decisions.into());
    }
    Ok(decisions)
}

/// Require exactly the supplied files plus the decisions, without following symlinks.
fn check_files(session: &Session) -> Result<()> {
    let failed = |e| Operation::Workspace.failed(e);
    let mut copies = 0;
    let mut decided = false;
    for entry in fs::read_dir(session.workspace).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let name = entry.file_name();
        // A symlink could replace a note with any file readable by the user.
        if !entry.file_type().map_err(failed)?.is_file() {
            return Err(EditError::Files.into());
        }
        if name == DECISIONS {
            decided = true;
        } else if (0..session.notes.len()).any(|i| name == *copy_name(i)) {
            copies += 1;
        } else if name != "index.toon" {
            return Err(EditError::Files.into());
        }
    }
    if copies != session.notes.len() {
        return Err(EditError::Files.into());
    }
    if !decided {
        return Err(EditError::Decisions.into());
    }
    Ok(())
}

/// Compare the structure of an edited note with its original.
fn check_note(session: &Session, note: &Path, original: &str, text: &str) -> Result<()> {
    let had_fields = frontmatter_fields(original).is_ok_and(|fields| !fields.is_empty());
    if !frontmatter_fields(text).is_ok_and(|fields| !had_fields || !fields.is_empty()) {
        return Err(EditError::Frontmatter(note_label(note)).into());
    }
    if adds_broken_link(session.knowledge, original, text) {
        return Err(EditError::BrokenLink(note_label(note)).into());
    }
    Ok(())
}
