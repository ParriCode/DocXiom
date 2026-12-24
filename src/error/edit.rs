//! Rejected documentation proposals. The knowledge repository is never modified.

use errxiom::Diagnose;
use thiserror::Error;

/// Reasons to discard every edit of one agent run.
///
/// Labels hold validated note names. Agent output is never quoted.
#[derive(Debug, Error, Diagnose)]
#[category("EDIT")]
pub enum EditError {
    /// Editing needs the whole change. A shortened one could hide the relevant line.
    #[code(1)]
    #[details("Edit · evidence size · {0} bytes")]
    #[reason(
        "The changes and note path inventory exceed the agent input limit. No agent was started."
    )]
    #[solution(
        "Process fewer commits at a time. If the note inventory alone exceeds 256 KiB, use a smaller documentation repository."
    )]
    #[error("evidence exceeds the edit limit: {0} bytes")]
    TooLarge(usize),
    /// Missing, malformed or incomplete JSON response.
    #[code(2)]
    #[details("Edit · JSON response")]
    #[reason(
        "The agent returned invalid or incomplete decisions. The proposal was discarded and your notes are unchanged."
    )]
    #[solution("Check that the script returns JSON with one explained decision per supplied note.")]
    #[error("invalid or incomplete decisions")]
    Decisions,
    /// The proposed text cannot be applied to the original.
    #[code(4)]
    #[details("Edit · decision check")]
    #[reason(
        "The proposed change cannot be applied unambiguously.{0} The proposal was discarded and your notes are unchanged."
    )]
    #[solution(
        "Request distinct, unique matches in the original note or a complete nonempty rewrite."
    )]
    #[error("invalid edit")]
    Mismatch(String),
    /// The YAML header was removed or can no longer be parsed.
    #[code(5)]
    #[details("Edit · frontmatter check")]
    #[reason(
        "An edit damaged the YAML frontmatter.{0} The proposal was discarded and your notes are unchanged."
    )]
    #[solution("Retry. If it happens again, check the agent instructions.")]
    #[error("edited note has invalid frontmatter")]
    Frontmatter(String),
    /// An agent-supplied path conflicts with the vault layout.
    #[code(8)]
    #[details("Edit · creation path")]
    #[reason(
        "A proposed note path is unsafe or conflicts with another file. No proposal was published."
    )]
    #[solution(
        "Choose a new relative .md path with a unique title, outside ignored or hidden folders and symlinks."
    )]
    #[error("invalid new note path")]
    Path,
    /// A new link points to a note that does not exist.
    #[code(6)]
    #[details("Edit · link check")]
    #[reason(
        "A proposed change would break a note link.{0} The proposal was discarded and your notes are unchanged."
    )]
    #[solution("Update incoming links in the same proposal or keep the linked note.")]
    #[error("edited note has a broken link")]
    BrokenLink(String),
}
