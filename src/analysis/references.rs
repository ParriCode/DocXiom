//! Choose the search terms that describe a change.

use super::model::Change;
use std::collections::{BTreeMap, BTreeSet};

/// Split text into words. Underscores stay inside identifiers.
pub(super) fn terms(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|s| !s.is_empty())
}

/// How one term takes part in the compared changes.
#[derive(Debug, Default)]
pub struct Reference {
    /// One-based indexes of the files that lost this term. Empty unless the term
    /// was removed and no changed line adds it back.
    pub replaced_in: BTreeSet<usize>,
}

/// Extract distinct search terms from changed lines.
///
/// Lines that only moved, even between files, cancel out. A term that was
/// removed and not added back is what an outdated note may still say. Numbers
/// qualify only in that case, since they are ambiguous.
pub fn extract_references(changes: &[Change]) -> BTreeMap<String, Reference> {
    let mut balance: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    for change in changes {
        let (removed, added) = balance.entry(change.text.trim()).or_default();
        *(if change.op == '-' { removed } else { added }) += 1;
    }
    let mut added = BTreeSet::new();
    let mut removed: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    for change in changes {
        let (before, after) = balance[change.text.trim()];
        if before == after {
            continue;
        }
        for term in terms(&change.text).map(str::to_lowercase) {
            if change.op == '-' {
                removed.entry(term).or_default().insert(change.file);
            } else {
                added.insert(term);
            }
        }
    }
    let mut references = BTreeMap::new();
    for (term, files) in removed {
        if added.contains(&term) {
            continue;
        }
        if is_number(&term) || is_identifier(&term) {
            references.insert(term, Reference { replaced_in: files });
        }
    }
    for term in added.into_iter().filter(|term| is_identifier(term)) {
        references.insert(term, Reference::default());
    }
    references
}

pub(super) fn is_number(term: &str) -> bool {
    term.bytes().all(|b| b.is_ascii_digit())
}

fn is_identifier(term: &str) -> bool {
    term.len() <= 64 && term.chars().any(char::is_alphabetic)
}
