//! Saved progress failures.

use errxiom::Diagnose;
use thiserror::Error;

/// Progress file validation and history checks.
#[derive(Debug, Error, Diagnose)]
#[category("STATE")]
pub enum StateError {
    /// The progress did not parse or did not match the expected TOML schema.
    #[code(1)]
    #[details("TOML · State::load")]
    #[reason("The state file contains invalid TOML or incompatible values{location}.")]
    #[solution("Check the syntax and field names in the state file.")]
    #[error("invalid state TOML{location}")]
    Toml {
        /// Safe location suffix for the diagnostic.
        location: String,
        /// Parser failure that may quote private values.
        #[source]
        source: Box<toml::de::Error>,
    },
    /// Encoding the progress failed before the replacement was written.
    #[code(2)]
    #[details("TOML · State::advance")]
    #[reason("The progress could not be converted to TOML. The previous progress is unchanged.")]
    #[solution("Check that repository paths are valid UTF-8.")]
    #[error("could not serialize state")]
    Serialize(#[source] toml::ser::Error),
    /// An entry violates the requirement described by the static label.
    #[code(3)]
    #[details("State · validation")]
    #[reason("The saved progress is invalid. {0}")]
    #[solution("Correct the indicated value in the state file.")]
    #[error("invalid state: {0}")]
    Invalid(&'static str),
    /// The saved commit is not an ancestor of the inspected commit. Never choose a new base silently.
    #[code(4)]
    #[details("State · ancestry check")]
    #[reason("The last processed commit is no longer part of the branch history.")]
    #[solution(
        "Review the rewritten history, then correct last_processed_commit in the state file. To inspect a range meanwhile, run DocXiom scan --since <REV>."
    )]
    #[error("last processed commit is not an ancestor")]
    Diverged,
    /// The completed commit does not belong to the named branch.
    #[code(5)]
    #[details("State · State::advance")]
    #[reason(
        "The completed commit is not part of the source branch. The previous progress is unchanged."
    )]
    #[solution("Check whether the branch was rewritten, then scan it again.")]
    #[error("completed commit is outside the branch")]
    OutsideBranch,
}
