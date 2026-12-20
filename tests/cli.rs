use std::process::Command;

#[test]
fn workflow_commands_trace_only_the_planned_calls() {
    for name in ["scan", "integrate", "run"] {
        let output = Command::new(env!("CARGO_BIN_EXE_DocXiom"))
            .arg(name)
            .env("NO_COLOR", "1")
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success() && output.stdout.is_empty(),
            "{name}"
        );
        let calls: Vec<_> = log
            .lines()
            .map(|line| {
                assert!(
                    line.contains("WARN")
                        && (line.ends_with("is not implemented yet")
                            || line.ends_with("skipped in workflow preview")),
                    "{line}"
                );
                line.split_whitespace().nth(1).unwrap()
            })
            .collect();
        assert_eq!(calls[0], name);
        let stages: Vec<_> = calls
            .iter()
            .copied()
            .filter(|call| {
                matches!(
                    *call,
                    "scan" | "integrate" | "update_documentation" | "git::merge_into_integrate"
                )
            })
            .collect();
        if name == "scan" {
            assert_eq!(stages, ["scan"]);
        } else {
            assert_eq!(
                stages,
                [
                    "integrate",
                    "scan",
                    "update_documentation",
                    "scan",
                    "git::merge_into_integrate"
                ]
            );
        }
        assert!(calls.contains(&"git::committed_diff"));
    }
}
