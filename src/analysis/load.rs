//! Read every input before analysis starts. Only this phase accesses Git or saved progress.

use super::{
    model::{BaseOrigin, Inputs, KnowledgeBase, SourceChanges},
    patch::changed_lines,
};
use crate::{
    Result,
    config::{DocxiomConfig, Repository},
    error::{AnalysisError, DocumentError},
    git,
    state::State,
};
use std::{collections::BTreeMap, path::Path};
use vaultdb_core::{LinkGraph, Record, Value, frontmatter};

/// Check the configuration, then load the vault and all sources in order.
/// Any failure stops the scan before analysis.
pub(super) fn inputs(config: &DocxiomConfig, since: Option<&str>) -> Result<Inputs> {
    let vault = required_vault(config)?;
    // An explicit revision stays usable while the saved progress needs repair.
    let state = match since {
        Some(_) => State::default(),
        None => State::load(&config.state_path())?,
    };
    let knowledge = load_knowledge_base(vault).map_err(|e| e.scoped(None))?;
    let sources = config
        .git_repositories
        .iter()
        .map(|repo| source_changes(repo, since, &state).map_err(|e| e.scoped(Some(&repo.name))))
        .collect::<Result<_>>()?;
    Ok(Inputs { knowledge, sources })
}

/// Return the knowledge repository after checking that both roles are configured.
pub(crate) fn required_vault(config: &DocxiomConfig) -> Result<&Path> {
    let vault = config
        .git_knowledge_database
        .as_deref()
        .ok_or(AnalysisError::MissingKnowledgeBase)?;
    if config.git_repositories.is_empty() {
        return Err(AnalysisError::MissingSources.into());
    }
    Ok(vault)
}

fn head(root: &Path) -> Result<String> {
    git::head_commit(root)?.ok_or(AnalysisError::NoCommits.into())
}

/// Parse the YAML header of a note. A note without one has no fields.
pub(crate) fn frontmatter_fields(text: &str) -> vaultdb_core::Result<BTreeMap<String, Value>> {
    match frontmatter::extract_frontmatter(text) {
        Some((yaml, _)) => frontmatter::parse_frontmatter(yaml),
        None => Ok(BTreeMap::new()),
    }
}

/// Parse committed Markdown and build one VaultDB graph for this scan.
///
/// # Errors
/// Returns an error on Git or encoding failures. Malformed frontmatter returns
/// [`std::io::ErrorKind::InvalidData`] with the note path and no note contents.
pub fn load_knowledge_base(root: &Path) -> Result<KnowledgeBase> {
    let tip = head(root)?;
    let mut records = Vec::new();
    for (path, text) in git::markdown_blobs(root, &tip)? {
        let fields = frontmatter_fields(&text).map_err(|source| DocumentError::Frontmatter {
            note: crate::error::note_label(&path),
            path: path.clone(),
            source: Box::new(source),
        })?;
        records.push(Record {
            path,
            fields,
            raw_content: Some(text),
        });
    }
    let graph = LinkGraph::build(&records);
    Ok(KnowledgeBase {
        tip,
        records,
        graph,
    })
}

/// Pin one source, choose its base and read the complete comparison.
pub(super) fn source_changes(
    repo: &Repository,
    since: Option<&str>,
    state: &State,
) -> Result<SourceChanges> {
    // Hand-written paths can be relative. Progress uses canonical roots.
    let root = git::repository_root(&repo.path)?;
    let branch = git::current_branch(&root)?;
    let tip = head(&root)?;
    let (from, base_origin) = match (since, &branch) {
        (Some(rev), _) => (Some(rev), BaseOrigin::Since),
        (None, Some(branch)) => match state.baseline(&root, branch, &tip)? {
            Some(commit) => (Some(commit), BaseOrigin::LastProcessed),
            None => (None, BaseOrigin::FirstParent),
        },
        (None, None) => (None, BaseOrigin::FirstParent),
    };
    let (base, files, patch) = git::scan_diff(&root, &tip, from)?;
    if files.iter().any(|path| path.to_str().is_none()) {
        return Err(AnalysisError::PathEncoding.into());
    }
    let changes = changed_lines(&files, &patch)?;
    Ok(SourceChanges {
        repository: repo.name.clone(),
        root,
        branch,
        base,
        base_origin,
        tip,
        files,
        changes,
    })
}
