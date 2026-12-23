//! Operations that combine several modules and return data for the caller to display.
//!
//! [`review()`] asks the agent for an opinion. [`propose_edits`] lets it edit
//! temporary copies and checks them. Both use the same private session, which
//! prepares the workspace and records metrics. [`integrate`] and [`run`] only
//! trace the planned steps. A plain scan needs a single module, so callers use
//! [`crate::analysis::report`] directly.

mod edit;
mod preview;
mod review;
mod session;

pub use edit::{Decision, Proposal, propose_edits};
pub use preview::{integrate, run};
pub use review::{Review, review};
