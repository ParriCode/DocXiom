//! Collect committed evidence and rank Markdown notes for human or agent review.
//! Repository text is untrusted data. A match does not establish a discrepancy.

use crate::{config::DocxiomConfig, failure::with_context, git};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::{Path, PathBuf},
};
use vaultdb_core::{LinkGraph, Record, frontmatter};

/// One pinned Markdown snapshot shared by all source comparisons.
pub struct KnowledgeBase {
    tip: String,
    records: Vec<Record>,
    graph: LinkGraph,
}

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

/// A compact, deterministic comparison of one project's committed revisions.
#[derive(Serialize)]
pub struct AnalysisReport {
    /// Configured source name.
    pub repository: String,
    /// Current branch, if attached.
    pub branch: Option<String>,
    /// Comparison commit, absent for an initial commit.
    pub base: Option<String>,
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

fn head(root: &Path) -> io::Result<String> {
    git::head_commit(root)?
        .ok_or_else(|| io::Error::other(format!("no commits in '{}'", root.display())))
}

/// Parse committed Markdown and build one VaultDB graph for this scan.
///
/// # Errors
/// Returns an error on Git or encoding failures. Malformed frontmatter returns
/// [`io::ErrorKind::InvalidData`] with the note path and no note contents.
pub fn load_knowledge_base(root: &Path) -> io::Result<KnowledgeBase> {
    let tip = head(root)?;
    let mut records = Vec::new();
    for (path, text) in git::markdown_blobs(root, &tip)? {
        let fields = match frontmatter::extract_frontmatter(&text) {
            Some((yaml, _)) => frontmatter::parse_frontmatter(yaml).map_err(|_| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("invalid YAML frontmatter in {path:?}"),
                )
            })?,
            None => BTreeMap::new(),
        };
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

fn coordinate(token: Option<&str>) -> io::Result<usize> {
    token
        .and_then(|s| s.get(1..))
        .and_then(|s| s.split(',').next()?.parse().ok())
        .ok_or_else(|| io::Error::other("invalid Git hunk header"))
}

/// Pair patch sections with the ordered NUL-delimited paths, avoiding Git's path quoting.
fn changed_lines(files: &[PathBuf], patch: &[u8]) -> io::Result<Vec<Change>> {
    let mut changes = Vec::new();
    let mut file: usize = 0;
    let (mut old, mut new) = (0, 0);
    let mut hunk = false;
    let text = std::str::from_utf8(patch).map_err(|e| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Git patch is not valid UTF-8 at byte {}", e.valid_up_to()),
        )
    })?;
    for line in text.lines() {
        if line.starts_with("diff --git ") {
            file += 1;
            hunk = false;
        } else if let Some(header) = line.strip_prefix("@@ ") {
            let mut fields = header.split_whitespace();
            old = coordinate(fields.next())?;
            new = coordinate(fields.next())?;
            hunk = true;
        } else if hunk {
            let (op, number) = match line.as_bytes().first() {
                Some(b'+') => {
                    new += 1;
                    ('+', new - 1)
                }
                Some(b'-') => {
                    old += 1;
                    ('-', old - 1)
                }
                Some(b' ') => {
                    old += 1;
                    new += 1;
                    continue;
                }
                _ => continue,
            };
            files
                .get(file.saturating_sub(1))
                .ok_or_else(|| io::Error::other("missing patch path"))?;
            changes.push(Change {
                file,
                op,
                line: number,
                text: line[1..].to_owned(),
            });
        }
    }
    if file != files.len() {
        return Err(io::Error::other("Git patch and file list disagree"));
    }
    Ok(changes)
}

fn terms(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|s| !s.is_empty())
}

/// Extract distinct identifiers from changed lines, ignoring common syntax.
pub fn extract_references(changes: &[Change]) -> BTreeSet<String> {
    changes
        .iter()
        .flat_map(|c| terms(&c.text))
        .filter(|s| s.len() >= 3 && s.len() <= 64 && s.chars().any(char::is_alphabetic))
        .map(str::to_lowercase)
        .filter(|s| {
            !matches!(
                s.as_str(),
                "the"
                    | "and"
                    | "for"
                    | "let"
                    | "pub"
                    | "use"
                    | "mut"
                    | "self"
                    | "true"
                    | "false"
                    | "return"
                    | "const"
                    | "struct"
                    | "impl"
                    | "string"
                    | "function"
                    | "from"
                    | "import"
                    | "with"
                    | "que"
                    | "los"
                    | "las"
                    | "del"
                    | "para"
            )
        })
        .collect()
}

#[derive(Default)]
struct Evidence {
    hits: BTreeMap<String, (usize, usize)>,
    via: BTreeSet<String>,
}

fn find_related_documents(
    knowledge: &KnowledgeBase,
    files: &[PathBuf],
    refs: &BTreeSet<String>,
) -> BTreeMap<PathBuf, Evidence> {
    let mut found = BTreeMap::new();
    let mut paths = BTreeMap::new();
    for file in files {
        if let Some(name) = file.file_name().and_then(|name| name.to_str()) {
            paths.insert(name.to_lowercase(), 5);
        }
        paths.insert(file.display().to_string().to_lowercase(), 8);
    }
    for note in &knowledge.records {
        let mut evidence = Evidence::default();
        let title = note.virtual_name();
        for (i, text) in std::iter::once(title.as_str())
            .chain(note.raw_content.as_deref().unwrap_or_default().lines())
            .enumerate()
        {
            let lower = text.to_lowercase();
            for word in terms(&lower).filter(|w| refs.contains(*w)) {
                evidence.hits.entry(word.to_owned()).or_insert((i, 3));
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
    found
}

/// Expand only the original matches by one hop, skipping ambiguous titles.
fn analyze_links(knowledge: &KnowledgeBase, found: &mut BTreeMap<PathBuf, Evidence>) {
    let graph = &knowledge.graph;
    for source in found.keys().cloned().collect::<Vec<_>>() {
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

/// Rank notes for one source against the given vault. Default to the first
/// parent of HEAD, or the empty tree for the first commit.
///
/// # Errors
/// Returns an error if Git cannot read the requested revisions or patch.
/// Non-UTF-8 filenames and text patches return [`io::ErrorKind::InvalidData`].
pub fn build_report(
    knowledge: &KnowledgeBase,
    repo: &crate::config::Repository,
    since: Option<&str>,
) -> io::Result<AnalysisReport> {
    let root = &repo.path;
    let tip = head(root)?;
    let (base, files, patch) = git::scan_diff(root, &tip, since)?;
    if files.iter().any(|path| path.to_str().is_none()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "changed file path is not valid UTF-8",
        ));
    }
    let mut changes = changed_lines(&files, &patch)?;
    let refs = extract_references(&changes);
    let mut found = find_related_documents(knowledge, &files, &refs);
    analyze_links(knowledge, &mut found);
    let mut documents: Vec<_> = found
        .into_iter()
        .map(|(path, e)| {
            let weight = e.hits.values().map(|(_, w)| w).sum::<usize>() + e.via.len().min(2);
            let mut hits: Vec<_> = e.hits.into_iter().collect();
            hits.sort_by_key(|(_, (_, w))| std::cmp::Reverse(*w));
            let references = hits
                .into_iter()
                .take(6)
                .map(|(term, (line, _))| format!("{term}@{line}"))
                .collect::<Vec<_>>()
                .join(" ");
            DocumentMatch {
                document: path.display().to_string(),
                weight,
                references,
                via: e.via.into_iter().take(2).collect::<Vec<_>>().join(" | "),
            }
        })
        .collect();
    documents.sort_by_key(|d| std::cmp::Reverse(d.weight));
    let omitted_documents = documents.len().saturating_sub(12);
    documents.truncate(12);
    let omitted_lines = changes.len().saturating_sub(40);
    changes.truncate(40);
    for change in &mut changes {
        if change.text.chars().count() > 160 {
            change.text = change.text.chars().take(159).chain(['…']).collect();
        }
    }
    Ok(AnalysisReport {
        repository: repo.name.clone(),
        branch: git::current_branch(root)?,
        base,
        tip,
        files,
        changes,
        omitted_lines,
        documents,
        omitted_documents,
    })
}

/// Committed evidence for all configured sources.
#[derive(Serialize)]
pub struct ScanReport {
    /// Pinned knowledge base revision.
    pub knowledge_commit: String,
    /// Reports in configuration order.
    pub sources: Vec<AnalysisReport>,
}

/// Encode ranked evidence as a single TOON payload without calling an agent.
///
/// # Errors
/// Returns an error for incomplete configuration, unreadable snapshots or
/// a serialization failure. No partial payload is returned.
pub fn scan(config: &DocxiomConfig, since: Option<&str>) -> io::Result<String> {
    serde_toon::to_string(&report(config, since)?).map_err(io::Error::other)
}

/// Collect structured evidence for display without serializing it.
///
/// # Errors
/// Returns configuration or snapshot errors as described in [`scan`].
pub fn report(config: &DocxiomConfig, since: Option<&str>) -> io::Result<ScanReport> {
    prepare(config, since).map(|(_, report)| report)
}

fn prepare(config: &DocxiomConfig, since: Option<&str>) -> io::Result<(KnowledgeBase, ScanReport)> {
    let vault = config
        .git_knowledge_database
        .as_deref()
        .ok_or_else(|| io::Error::other("select a knowledge repository with set <PATH>"))?;
    if config.git_repositories.is_empty() {
        return Err(io::Error::other("register a source with add <PATH>"));
    }
    let knowledge =
        load_knowledge_base(vault).map_err(|e| with_context(e, "could not load knowledge base"))?;
    let sources = config
        .git_repositories
        .iter()
        .map(|repo| {
            build_report(&knowledge, repo, since)
                .map_err(|e| with_context(e, format!("could not analyze source {:?}", repo.name)))
        })
        .collect::<io::Result<Vec<_>>>()?;
    let context = ScanReport {
        knowledge_commit: knowledge.tip.clone(),
        sources,
    };
    Ok((knowledge, context))
}

/// Review one scan with the configured Unix script. Skip unchanged sources
/// collectively when the comparison contains no changed files.
///
/// The script receives TOON and temporary copies of ranked notes from the
/// same committed snapshot. Only invoke scripts trusted by the user.
///
/// # Errors
/// Propagates scan, workspace, serialization and agent failures.
#[cfg(unix)]
pub fn review(config: &DocxiomConfig, since: Option<&str>) -> io::Result<String> {
    use std::fs;
    let settings = config
        .agent
        .as_ref()
        .filter(|a| !a.script.as_os_str().is_empty())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "configure a script with agent script <PATH> before scan --agent",
            )
        })?;
    let (knowledge, context) = prepare(config, since)?;
    if context.sources.iter().all(|source| source.files.is_empty()) {
        return Ok("No committed changes to review.".into());
    }
    let toon = serde_toon::to_string(&context).map_err(io::Error::other)?;
    let selected: BTreeSet<_> = context
        .sources
        .iter()
        .flat_map(|source| &source.documents)
        .map(|note| Path::new(&note.document))
        .collect();
    let workspace =
        tempfile::tempdir().map_err(|e| with_context(e, "cannot create review workspace"))?;
    let result = (|| {
        // Generated names keep repository paths and AGENTS.md out of policy discovery.
        let mut index = BTreeMap::new();
        for note in &knowledge.records {
            if selected.contains(note.path.as_path()) {
                let name = format!("note-{}.md", index.len() + 1);
                let text = note
                    .raw_content
                    .as_deref()
                    .ok_or_else(|| io::Error::other("missing committed note text"))?;
                fs::write(workspace.path().join(&name), text)
                    .map_err(|e| with_context(e, "cannot prepare review note"))?;
                index.insert(name, &note.path);
            }
        }
        let mapping = serde_toon::to_string(&index).map_err(io::Error::other)?;
        fs::write(workspace.path().join("index.toon"), mapping)
            .map_err(|e| with_context(e, "cannot prepare review index"))?;
        let response = crate::agent::execute(settings, workspace.path(), &toon)?;
        if response.output.trim().is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "agent returned an empty review",
            ));
        }
        Ok(response.output)
    })();
    match (result, workspace.close()) {
        (result, Ok(())) => result,
        (Ok(_), Err(e)) => Err(with_context(e, "cannot remove review workspace")),
        (Err(e), Err(cleanup)) => Err(crate::failure::with_secondary(
            e,
            "cannot remove review workspace",
            cleanup,
        )),
    }
}
