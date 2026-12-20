//! Configuration and repository management used by the CLI.
//!
//! Use [`config::DocxiomConfig::instance`] for shared CLI state or
//! [`config::DocxiomConfig::load_config`] for an independent configuration.
//! Configuration changes inspect local Git working trees and persist TOML;
//! no change detection, scheduler, or AI agent is implemented yet.
pub mod config;
