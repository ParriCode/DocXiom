//! Configuration and repository management used by the CLI.
//!
//! Use [`config::DocxiomConfig::instance`] for shared CLI state or
//! [`config::DocxiomConfig::load_config`] for an independent configuration.
//! Configuration changes inspect local Git working trees and persist TOML;
//! [`git`] also exposes inspection and explicit local writes independently of the CLI preview.
pub mod config;
pub mod git;
