//! Find notes that mention the changed terms or files.

use super::{
    model::{Evidence, Findings, KnowledgeBase},
    references::{Reference, terms},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

// A removed value outweighs a shared word. A full path also matches its basename.
const REPLACED_WEIGHT: usize = 5;
const TERM_WEIGHT: usize = 3;
const BASENAME_WEIGHT: usize = 5;
const PATH_WEIGHT: usize = 8;

/// Record each distinct term or path once per note, at its first line.
pub(super) fn find_related_documents(
    knowledge: &KnowledgeBase,
    files: &[PathBuf],
    refs: &BTreeMap<String, Reference>,
) -> Findings {
    let mut found = BTreeMap::new();
    let mut paths = BTreeMap::new();
    for file in files {
        if let Some(name) = basename(file) {
            paths.insert(name, BASENAME_WEIGHT);
        }
        paths.insert(file.display().to_string().to_lowercase(), PATH_WEIGHT);
    }
    let mut located = BTreeSet::new();
    for note in &knowledge.records {
        let mut evidence = Evidence::default();
        let title = note.virtual_name();
        for (i, text) in std::iter::once(title.as_str())
            .chain(note.raw_content.as_deref().unwrap_or_default().lines())
            .enumerate()
        {
            let lower = text.to_lowercase();
            for word in terms(&lower) {
                let Some(reference) = refs.get(word) else {
                    continue;
                };
                let weight = if reference.replaced_in.is_empty() {
                    TERM_WEIGHT
                } else {
                    located.insert(word.to_owned());
                    REPLACED_WEIGHT
                };
                evidence.hits.entry(word.to_owned()).or_insert((i, weight));
            }
            for (path, weight) in &paths {
                if lower.contains(path) {
                    evidence.hits.entry(path.clone()).or_insert((i, *weight));
                }
            }
        }
        if !evidence.hits.is_empty() {
            found.insert(note.path.clone(), evidence);
        }
    }
    // No note repeats these values, so favor the notes about their original files.
    // Count each file once: a large deletion must not outweigh direct evidence.
    let origins: BTreeSet<_> = refs
        .iter()
        .filter(|(term, _)| !located.contains(*term))
        .flat_map(|(_, reference)| &reference.replaced_in)
        .filter_map(|file| basename(files.get(file.checked_sub(1)?)?))
        .collect();
    for evidence in found.values_mut() {
        for name in &origins {
            if let Some((_, weight)) = evidence.hits.get_mut(name) {
                *weight += REPLACED_WEIGHT;
            }
        }
    }
    found
}

fn basename(file: &Path) -> Option<String> {
    Some(file.file_name()?.to_str()?.to_lowercase())
}
