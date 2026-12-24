//! Settings failures.

use errxiom::Diagnose;
use std::path::PathBuf;
use thiserror::Error;

/// Configuration validation and persistence failures.
#[derive(Debug, Error, Diagnose)]
#[category("CFG")]
pub enum ConfigError {
    /// The settings did not parse or did not match the expected TOML schema.
    #[code(1)]
    #[details("TOML · DocxiomConfig::parse_config")]
    #[reason("The settings contain invalid TOML or incompatible values{location}.")]
    #[solution("Check the syntax and field types in .docxiom/config.toml.")]
    #[error("configuration file '{}' has invalid TOML or incompatible configuration values{location}.", path.display())]
    Toml {
        /// Settings file being decoded. Keep the full path out of diagnostics.
        path: PathBuf,
        /// Safe location suffix for the diagnostic.
        location: String,
        /// One-based input line when the parser supplied a usable span.
        line: Option<usize>,
        /// Parser failure that may quote private configuration values.
        #[source]
        source: Box<toml::de::Error>,
    },
    /// Encoding settings as TOML failed before the replacement was written.
    #[code(2)]
    #[details("TOML · DocxiomConfig::save")]
    #[reason("The settings could not be converted to TOML.")]
    #[solution("Check that repository and agent paths are valid UTF-8.")]
    #[error("could not serialize configuration")]
    Serialize(#[source] toml::ser::Error),
    /// The settings violate a configuration invariant described by the static label.
    #[code(3)]
    #[details("Configuration · validation")]
    #[reason("The configuration is invalid. {0}")]
    #[solution("Correct the indicated setting in .docxiom/config.toml.")]
    #[error("invalid configuration: {0}")]
    Invalid(&'static str),
    /// An agent setting name or value was rejected before persistence.
    #[code(4)]
    #[details("Configuration · set_agent_option")]
    #[reason("Invalid agent setting. {0}")]
    #[solution("Run DocXiom agent --help to check the accepted values.")]
    #[error("{0}")]
    InvalidOption(&'static str),
    /// The canonical root already belongs to a source or the knowledge base.
    #[code(5)]
    #[details("Configuration · add_repository")]
    #[reason("This repository is already registered.")]
    #[solution("Run DocXiom list to check its current role.")]
    #[error("repository already registered")]
    DuplicateRepository,
    /// The selected progress file cannot be used. The label explains the violated requirement.
    #[code(6)]
    #[details("Configuration · set_state_path")]
    #[reason("The state location is invalid. {0}")]
    #[solution("Choose a file for the progress or run DocXiom state path default.")]
    #[error("invalid state location: {0}")]
    StatePath(&'static str),
}
