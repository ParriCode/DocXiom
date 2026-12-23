//! Warning-only previews of the planned integration. They read and write nothing.

use tracing::warn;

fn preview_scan() {
    warn!("scan skipped in workflow preview");
    inspect_knowledge_base();
    inspect_sources();
    detect_discrepancies();
}

/// Select the documentation snapshot for this pass.
fn inspect_knowledge_base() {
    warn!("inspect_knowledge_base is not implemented yet");
    warn!("git::repository_root skipped in workflow preview");
    warn!("git::pending_commits skipped in workflow preview");
}

/// Collect evidence from committed source revisions only.
fn inspect_sources() {
    warn!("inspect_sources is not implemented yet");
    warn!("git::repository_root skipped in workflow preview");
    warn!("git::changed_files skipped in workflow preview");
    warn!("git::committed_diff skipped in workflow preview");
}

/// Identify documentation gaps independently of whether a Git diff exists.
fn detect_discrepancies() {
    warn!("detect_discrepancies is not implemented yet");
}

/// Trace one integration. The future workflow must stop on any failure
/// and block merging if the second scan still reports discrepancies.
pub fn integrate() {
    warn!("integrate is not implemented yet");
    warn!("git::create_branch skipped in workflow preview");
    warn!("git::create_worktree skipped in workflow preview");
    warn!("git::repository_status skipped in workflow preview");
    preview_scan();
    update_documentation();
    warn!("git::commit_changes skipped in workflow preview");
    preview_scan();
    warn!("git::recheck_revisions skipped in workflow preview");
    warn!("git::merge_into_integrate skipped in workflow preview");
    // Progress moves last, so any earlier failure keeps the previous commit.
    warn!("state::advance skipped in workflow preview");
}

/// Apply agent edits to the isolated documentation candidate.
fn update_documentation() {
    warn!("update_documentation is not implemented yet");
}

/// Trace one cycle of the future configurable integration schedule.
pub fn run() {
    warn!("run is not implemented yet");
    integrate();
}
