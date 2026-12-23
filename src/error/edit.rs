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
    #[reason("The change is too large to send to the agent in full. No agent was started.")]
    #[solution("Process fewer commits at a time.")]
    #[error("evidence exceeds the edit limit: {0} bytes")]
    TooLarge(usize),
    /// `decisions.json` is missing, malformed or does not cover exactly the supplied copies.
    #[code(2)]
    #[details("Edit · decisions.json")]
    #[reason(
        "The agent did not explain its decision for every note. The proposal was discarded and your notes are unchanged."
    )]
    #[solution("Retry, or check that the script lets the agent write decisions.json.")]
    #[error("invalid or incomplete decisions")]
    Decisions,
    /// The agent created, deleted or replaced workspace files.
    #[code(3)]
    #[details("Edit · workspace files")]
    #[reason(
        "The agent created, deleted or replaced files instead of editing the notes. The proposal was discarded and your notes are unchanged."
    )]
    #[solution("Check the agent instructions before retrying.")]
    #[error("unexpected workspace files")]
    Files,
    /// The declared decision does not match the file contents.
    #[code(4)]
    #[details("Edit · decision check")]
    #[reason(
        "The agent's decision does not match its edits.{0} The proposal was discarded and your notes are unchanged."
    )]
    #[solution("Retry. If it happens again, check the agent instructions.")]
    #[error("decision does not match the edit")]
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
    /// A new link points to a note that does not exist.
    #[code(6)]
    #[details("Edit · link check")]
    #[reason(
        "An edit added a link to a missing note.{0} The proposal was discarded and your notes are unchanged."
    )]
    #[solution("Retry. If it happens again, check the agent instructions.")]
    #[error("edited note has a broken link")]
    BrokenLink(String),
    /// An edited copy is no longer UTF-8 text.
    #[code(7)]
    #[details("Edit · text encoding")]
    #[reason(
        "An edited note is not valid UTF-8.{0} The proposal was discarded and your notes are unchanged."
    )]
    #[solution("Retry. If it happens again, check the agent script.")]
    #[error("edited note is not UTF-8")]
    Encoding(String),
}
