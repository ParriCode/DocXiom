//! Apply structured proposals to committed text in memory.
//!
//! The checks find structural damage. They cannot tell whether a new statement
//! is true, so a person still reviews the resulting diff.

use super::session::{self, Session, copy_name};
use crate::{
    Result,
    agent::Task,
    analysis::{ScanReport, frontmatter_fields},
    config::DocxiomConfig,
    error::{EditError, note_label},
    metrics::ReviewMetrics,
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

/// Accepted edits for one scan. Nothing has been written to the knowledge repository.
pub struct Proposal {
    /// Candidate decisions in snapshot order followed by creations. Empty if the agent was not needed.
    pub decisions: Vec<Decision>,
    /// Evidence for the agent, with the revisions this proposal is based on.
    pub report: ScanReport,
    /// Measurements and token usage, or `None` if the agent was not needed.
    pub metrics: Option<ReviewMetrics>,
}

/// Validated operation in the dedicated documentation worktree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteAction {
    /// Leave the original intact.
    Keep,
    /// Replace the committed text.
    Update,
    /// Write a new Markdown file.
    Create,
    /// Remove a selected committed note after checking incoming links.
    Delete,
}

/// The agent's conclusion about one note.
#[derive(Debug)]
pub struct Decision {
    /// Path relative to the knowledge repository.
    pub note: PathBuf,
    /// Operation selected after validation.
    pub action: NoteAction,
    /// Complete text for creates and updates, absent for keeps and deletions.
    pub text: Option<String>,
    /// Untrusted agent explanation. Escape it before display.
    pub reason: String,
    /// Whether a person should resolve an uncertainty, even for an unchanged note.
    pub review: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    changes: Vec<Change>,
}

#[derive(Deserialize)]
struct Change {
    note: String,
    reason: String,
    review: bool,
    #[serde(flatten)]
    action: Action,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
enum Action {
    Keep {},
    Delete {},
    Create { content: String },
    Edit { edits: Vec<Replacement> },
    Rewrite { content: String },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Replacement {
    find: String,
    replace: String,
}

/// Ask the configured script to update the notes affected by one scan.
///
/// The agent receives every changed line and every related note inline. It does
/// not start when nothing changed. A change without matches can still warrant a new note.
///
/// # Errors
/// Returns [`EditError`] if the change is too large, a decision is missing or
/// invalid, a replacement is ambiguous, or an edit damages frontmatter or links.
/// One failed check discards the whole proposal. Scan, workspace and agent
/// failures are propagated.
pub fn propose_edits(config: &DocxiomConfig, since: Option<&str>) -> Result<Proposal> {
    let (report, result) = session::run(config, since, Task::Edit, |session| read_edits(&session))?;
    let (decisions, metrics) = result.unzip();
    Ok(Proposal {
        decisions: decisions.unwrap_or_default(),
        report,
        metrics,
    })
}

fn read_edits(session: &Session) -> Result<Vec<Decision>> {
    let response: Response =
        serde_json::from_str(&session.output).map_err(|_| EditError::Decisions)?;
    let mut changes = BTreeMap::new();
    let mut created = Vec::new();
    let mut titles: BTreeSet<_> = session
        .knowledge
        .notes()
        .filter_map(|(p, _)| p.file_stem()?.to_str().map(str::to_lowercase))
        .collect();
    for change in response.changes {
        if change.reason.trim().is_empty() {
            return Err(EditError::Decisions.into());
        }
        if let Action::Create { content } = change.action {
            let path = PathBuf::from(&change.note);
            let title = path
                .file_stem()
                .and_then(|s| s.to_str())
                .ok_or(EditError::Path)?;
            if path
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("AGENTS.md"))
                || !change.note.ends_with(".md")
                || title.trim().is_empty()
                || !titles.insert(title.to_lowercase())
                || change.note.split('/').any(|part| {
                    part.is_empty()
                        || part.starts_with('.')
                        || part.trim() != part
                        || part
                            .chars()
                            .any(|c| c.is_control() || r#"\:*?"<>|[]#"#.contains(c))
                })
            {
                return Err(EditError::Path.into());
            }
            check_note("", "", &content)?;
            created.push(Decision {
                note: path,
                action: NoteAction::Create,
                text: Some(content),
                reason: change.reason,
                review: change.review,
            });
            continue;
        }
        if changes.insert(change.note.clone(), change).is_some() {
            return Err(EditError::Decisions.into());
        }
    }
    if changes.len() != session.notes.len() {
        return Err(EditError::Decisions.into());
    }
    let mut decisions = Vec::new();
    for (i, &(note, original)) in session.notes.iter().enumerate() {
        let change = changes.remove(&copy_name(i)).ok_or(EditError::Decisions)?;
        let mismatch = || EditError::Mismatch(note_label(note));
        let (action, text) = match change.action {
            Action::Keep {} => (NoteAction::Keep, None),
            Action::Delete {} => (NoteAction::Delete, None),
            Action::Rewrite { content } => (NoteAction::Update, Some(content)),
            Action::Edit { edits } => (
                NoteAction::Update,
                Some(apply(original, edits).ok_or_else(mismatch)?),
            ),
            Action::Create { .. } => return Err(EditError::Decisions.into()),
        };
        if let Some(new) = &text {
            check_note(&note_label(note), original, new)?;
        }
        decisions.push(Decision {
            note: note.to_owned(),
            action,
            text,
            reason: change.reason,
            review: change.review || action == NoteAction::Delete,
        });
    }
    let destinations: BTreeSet<_> = created.iter().map(|d| d.note.as_path()).collect();
    if created
        .iter()
        .any(|d| d.note.ancestors().skip(1).any(|p| destinations.contains(p)))
    {
        return Err(EditError::Path.into());
    }
    decisions.extend(created);
    check_links(session, &decisions)?;
    Ok(decisions)
}

// Resolve all ranges against the snapshot so replacements cannot feed later edits.
fn apply(original: &str, edits: Vec<Replacement>) -> Option<String> {
    let mut ranges = Vec::new();
    for Replacement { find, replace } in edits {
        let start = original.find(&find)?;
        // rfind also detects overlapping occurrences such as "aa" in "aaa".
        if find.is_empty() || find == replace || original.rfind(&find)? != start {
            return None;
        }
        ranges.push((start, start + find.len(), replace));
    }
    ranges.sort_unstable_by_key(|r| r.0);
    let mut result = String::new();
    let mut cursor = 0;
    for (start, end, replace) in ranges {
        result.push_str(original.get(cursor..start)?);
        result.push_str(&replace);
        cursor = end;
    }
    result.push_str(original.get(cursor..)?);
    Some(result)
}

/// Compare the structure of an edited note with its original.
fn check_note(label: &str, original: &str, text: &str) -> Result<()> {
    if text.trim().is_empty() || text == original || text.contains('\0') {
        return Err(EditError::Mismatch(label.to_owned()).into());
    }
    let had_fields = frontmatter_fields(original).is_ok_and(|fields| !fields.is_empty());
    if !frontmatter_fields(text).is_ok_and(|fields| !had_fields || !fields.is_empty()) {
        return Err(EditError::Frontmatter(label.to_owned()).into());
    }
    Ok(())
}

// Compare both snapshots so unrelated pre-existing broken links stay out of scope.
fn check_links(session: &Session, decisions: &[Decision]) -> Result<()> {
    let before: BTreeMap<_, _> = session.knowledge.notes().collect();
    let mut after = before.clone();
    for d in decisions {
        if let Some(text) = &d.text {
            after.insert(&d.note, text);
        } else if d.action == NoteAction::Delete {
            after.remove(d.note.as_path());
        }
    }
    let old_targets = targets(&before);
    let new_targets = targets(&after);
    let deleting = decisions.iter().any(|d| d.action == NoteAction::Delete);
    for (path, text) in after {
        let original = before.get(path).copied().unwrap_or_default();
        if original == text && !deleting {
            continue;
        }
        let old_links = links(path, original);
        for link in links(path, text) {
            if !new_targets.contains(&link)
                && (old_targets.contains(&link) || !old_links.contains(&link))
            {
                return Err(EditError::BrokenLink(String::new()).into());
            }
        }
    }
    Ok(())
}

fn targets(notes: &BTreeMap<&Path, &str>) -> BTreeSet<String> {
    let mut result = BTreeSet::new();
    for path in notes.keys() {
        let stem = path.with_extension("");
        result.insert(format!("/{}", stem.display()).to_lowercase());
        if let Some(name) = stem.file_name() {
            result.insert(name.to_string_lossy().to_lowercase());
        }
    }
    result
}

fn links(path: &Path, text: &str) -> BTreeSet<String> {
    use vaultdb_core::links::{extract_links, extract_markdown_links};
    let mut result = BTreeSet::new();
    for link in extract_links(text) {
        let target = link.to_lowercase();
        let target = target.strip_suffix(".md").unwrap_or(&target);
        result.insert(if target.contains('/') {
            format!("/{}", target.trim_start_matches('/'))
        } else {
            target.to_owned()
        });
    }
    for (_, url) in extract_markdown_links(text) {
        let target = url
            .split(['#', '?'])
            .next()
            .unwrap_or_default()
            .trim_matches(['<', '>'])
            .replace("%20", " ")
            .to_lowercase();
        let Some(target) = target.strip_suffix(".md") else {
            continue;
        };
        if target.contains(':') || target.starts_with("//") {
            continue;
        }
        let mut dest = if target.starts_with('/') {
            PathBuf::new()
        } else {
            path.parent().map(Path::to_owned).unwrap_or_default()
        };
        for part in target.split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    dest.pop();
                }
                name => dest.push(name),
            }
        }
        result.insert(format!("/{}", dest.display()).to_lowercase());
    }
    result
}
