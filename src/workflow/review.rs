//! Ask the agent for a read-only opinion about the selected notes.

use super::session;
use crate::{
    Result, agent::Task, config::DocxiomConfig, error::AgentError, metrics::ReviewMetrics,
};

/// A completed agent review.
pub struct Review {
    /// Agent response, unmodified.
    pub text: String,
    /// Measurements, including token usage when the provider reported it.
    pub metrics: ReviewMetrics,
}

/// Review one scan with the configured Unix script.
///
/// The script receives TOON and temporary copies of ranked notes from the
/// same committed snapshot. Only invoke scripts trusted by the user. Returns
/// `None` without launching it when no source has changed files.
///
/// # Errors
/// Propagates scan, workspace, serialization and agent failures.
pub fn review(config: &DocxiomConfig, since: Option<&str>) -> Result<Option<Review>> {
    let (_, result) = session::run(config, since, Task::Review, |session| {
        if session.output.trim().is_empty() {
            return Err(AgentError::EmptyReview.into());
        }
        Ok(session.output)
    })?;
    Ok(result.map(|(text, metrics)| Review { text, metrics }))
}
