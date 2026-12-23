//! Configuration and repository management used by the CLI.
//!
//! Load settings with [`config::DocxiomConfig::load_config`]. Dependencies point
//! downwards: [`cli`] displays results, [`workflow`] combines modules, and
//! domain modules rely on [`git`], storage and [`error`].
//! Configuration changes inspect local Git working trees and persist TOML;
//! [`git`] also exposes inspection and explicit local writes independently of the CLI preview.
#![warn(missing_docs)]

pub mod agent;
pub mod analysis;
pub mod cli;
pub mod config;
pub mod error;
pub use error::{DocXiomError, Result};
pub use errxiom::{Diagnose, Diagnosis};
pub mod git;
pub mod metrics;
pub mod state;
mod storage;
pub mod workflow;
pub use cli::args;
