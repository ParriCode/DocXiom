//! Operations that combine several modules and return data for the caller to display.
//!
//! [`review()`] asks the agent for an opinion. [`propose_edits`] applies its
//! JSON proposals in memory. Both use the same private session, which
//! prepares the workspace and records metrics. [`integrate()`] publishes accepted
//! edits on a separate branch and saves progress. [`repeat()`] runs any operation periodically. A plain scan needs a single module, so callers use
//! [`crate::analysis::report`] directly.

mod edit;
mod integrate;
mod repeat;
mod review;
mod session;

pub use edit::{Decision, NoteAction, Proposal, propose_edits};
pub use integrate::{Integration, integrate};
pub use repeat::repeat;
pub use review::{Review, review};
