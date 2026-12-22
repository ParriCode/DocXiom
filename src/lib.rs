//! Configuration and repository management used by the CLI.
//!
//! Use [`config::DocxiomConfig::instance`] for shared CLI state or
//! [`config::DocxiomConfig::load_config`] for an independent configuration.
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
mod scan;
pub use cli::args;
