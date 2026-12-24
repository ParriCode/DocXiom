//! Check reference-based quality calculations and private metrics persistence.
use docxiom::metrics::{Evaluation, ReviewMetrics};

#[test]
fn quality_uses_a_reference_and_leaves_undefined_ratios_unknown() {
    let evaluation = Evaluation {
        true_positives: 3,
        false_positives: 9,
        false_negatives: 1,
    };
    assert_eq!(evaluation.precision(), Some(0.25));
    assert_eq!(evaluation.recall(), Some(0.75));
    let empty = Evaluation {
        true_positives: 0,
        false_positives: 0,
        false_negatives: 0,
    };
    assert_eq!(empty.precision(), None);
    assert_eq!(empty.recall(), None);
}

#[cfg(unix)]
#[test]
fn records_are_private_and_failed_writes_do_not_leave_partial_json() {
    use docxiom::{agent::AgentActivity, metrics::Revision};
    use std::{fs, os::unix::fs::PermissionsExt};
    let root = tempfile::tempdir().unwrap();
    let record = ReviewMetrics {
        schema_version: 2,
        task: docxiom::agent::Task::Review,
        docxiom_version: "test",
        recorded_unix_ms: None,
        knowledge_commit: "abc".into(),
        sources: vec![Revision {
            base: None,
            tip: "def".into(),
        }],
        succeeded: false,
        total_ms: 10,
        agent_ms: None,
        configured_model: None,
        configured_effort: None,
        timeout_seconds: 30,
        evidence_bytes: 20,
        prompt_bytes: None,
        selected_notes: 0,
        note_bytes: 0,
        candidate_matches: 0,
        usage: None,
        activity: AgentActivity::default(),
        selection_evaluation: None,
        review_evaluation: None,
    };
    let directory = root.path().join("metrics");
    record.save(&directory).unwrap();
    record.save(&directory).unwrap();
    let files: Vec<_> = fs::read_dir(&directory).unwrap().collect();
    assert_eq!(files.len(), 2);
    for file in files {
        let file = file.unwrap();
        assert_eq!(file.metadata().unwrap().permissions().mode() & 0o077, 0);
        let value: serde_json::Value =
            serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap();
        assert!(value["usage"].is_null() && value["agent_ms"].is_null());
        assert_eq!(value["succeeded"], false);
    }
    let blocked = root.path().join("blocked");
    fs::write(&blocked, "existing").unwrap();
    assert!(record.save(&blocked).is_err());
    assert_eq!(fs::read_to_string(blocked).unwrap(), "existing");
    assert_eq!(fs::read_dir(directory).unwrap().count(), 2);
}
