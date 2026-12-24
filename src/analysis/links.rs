//! Add the direct neighbors of matched notes using the VaultDB link graph.

use super::{
    model::{Findings, KnowledgeBase},
    references::is_number,
};

/// Expand only the original matches by one hop, skipping ambiguous titles.
/// A shared number alone is too weak to recommend the neighbors of a note.
pub(super) fn analyze_links(knowledge: &KnowledgeBase, found: &mut Findings) {
    let graph = &knowledge.graph;
    let origins: Vec<_> = found
        .iter()
        .filter(|(_, evidence)| evidence.hits.keys().any(|term| !is_number(term)))
        .map(|(path, _)| path.clone())
        .collect();
    for source in origins {
        let Some(name) = source.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if graph.is_ambiguous(name) {
            continue;
        }
        for target in graph
            .incoming_links(name)
            .into_iter()
            .chain(graph.outgoing_links(name))
        {
            let short = target.rsplit('/').next().unwrap_or(target);
            if graph.is_ambiguous(short) {
                continue;
            }
            if let Some(note) = graph
                .record_by_name(short)
                .filter(|note| note.path != source)
            {
                found
                    .entry(note.path.clone())
                    .or_default()
                    .via
                    .insert(source.display().to_string());
            }
        }
    }
}
