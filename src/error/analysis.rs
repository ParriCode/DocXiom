//! Failures reading notes and building reports.

use errxiom::Diagnose;
use std::{path::PathBuf, str::Utf8Error};
use thiserror::Error;

/// Errors reading committed Markdown. VaultDB diagnostics can include YAML values.
#[derive(Debug, Error, Diagnose)]
#[category("DOC")]
pub enum DocumentError {
    /// VaultDB rejected the YAML header of a committed note.
    #[code(1)]
    #[details("VaultDB · parse_frontmatter")]
    #[reason("A note has invalid YAML frontmatter.{note}")]
    #[solution("Check indentation, keys and quotes in the note header.")]
    #[error("invalid YAML frontmatter in {path:?}")]
    Frontmatter {
        /// Bounded note label with no directory components.
        note: String,
        /// Repository-relative path of the affected note.
        path: PathBuf,
        /// VaultDB parser failure. Its text may include private YAML values.
        #[source]
        source: Box<vaultdb_core::VaultdbError>,
    },
    /// The note body could not be decoded without replacing invalid bytes.
    #[code(2)]
    #[details("Markdown · {source}")]
    #[reason("A Markdown note is not valid UTF-8.{note}")]
    #[solution("Save the note as UTF-8 and commit the corrected version.")]
    #[error("Markdown {path:?} is not valid UTF-8 at byte {}", source.valid_up_to())]
    Encoding {
        /// Bounded note label with no directory components.
        note: String,
        /// Repository-relative path of the affected note.
        path: PathBuf,
        /// UTF-8 failure location without a copy of the note.
        #[source]
        source: Utf8Error,
    },
    /// A committed Markdown path cannot be represented as UTF-8.
    #[code(3)]
    #[details("Markdown path · {0}")]
    #[reason("A Markdown file name is not valid UTF-8.")]
    #[solution("Rename the file using UTF-8 and commit the change.")]
    #[error("Markdown path is not valid UTF-8")]
    Path(#[source] Utf8Error),
}

/// Failures preparing evidence or encoding a review payload.
#[derive(Debug, Error, Diagnose)]
#[category("SCAN")]
pub enum AnalysisError {
    /// A required repository has no HEAD commit to pin for the scan.
    #[code(1)]
    #[details("Analysis · head")]
    #[reason("The repository has no commits to inspect.")]
    #[solution("Select a repository with committed content or create its first commit.")]
    #[error("no commits in repository")]
    NoCommits,
    /// No documentation repository was selected before analysis.
    #[code(2)]
    #[details("Analysis · knowledge base selection")]
    #[reason("No knowledge base is selected.")]
    #[solution("Run DocXiom set <PATH> to select the documentation directory.")]
    #[error("missing knowledge repository")]
    MissingKnowledgeBase,
    /// The configuration contains no code sources to compare.
    #[code(3)]
    #[details("Analysis · source selection")]
    #[reason("No source repositories are registered.")]
    #[solution("Run DocXiom add <PATH> to register a source.")]
    #[error("no registered sources")]
    MissingSources,
    /// The committed patch contains invalid UTF-8. No partial evidence is returned.
    #[code(4)]
    #[details("Analysis · changed_lines · {0}")]
    #[reason("The changed text is not valid UTF-8.")]
    #[solution("Check the encoding of the changed files in both revisions.")]
    #[error("Git patch is not valid UTF-8 at byte {}", .0.valid_up_to())]
    PatchEncoding(#[source] Utf8Error),
    /// A changed source path cannot be represented in the text report.
    #[code(5)]
    #[details("Analysis · build_report")]
    #[reason("A changed file name is not valid UTF-8.")]
    #[solution("Check file names in the selected revisions.")]
    #[error("changed file path is not valid UTF-8")]
    PathEncoding,
    /// A selected record lacks the committed text needed for the review workspace.
    #[code(6)]
    #[details("Analysis · review")]
    #[reason("The selected note has no available text.")]
    #[solution("Check that the note exists in the analyzed revision.")]
    #[error("missing committed note text")]
    MissingNote,
    /// TOON serialization failed while preparing a report or workspace index.
    #[code(7)]
    #[details("Analysis · TOON serialization")]
    #[reason("The report could not be converted to TOON.")]
    #[solution("Inspect the report with DocXiom scan --pretty.")]
    #[error("could not serialize TOON")]
    Toon(#[source] Box<serde_toon::Error>),
}
