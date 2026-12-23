//! Operations that combine several modules and return data for the caller to display.
//!
//! [`review()`] analyzes the sources and consults the agent. [`integrate`] and
//! [`run`] only trace the planned steps. A plain scan needs a single module, so
//! callers use [`crate::analysis::report`] directly.

mod preview;
mod review;

pub use preview::{integrate, run};
pub use review::{Review, review};
