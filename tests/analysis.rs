//! Exercise the complete read-only CLI with disposable committed snapshots.
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

struct Workspace(PathBuf);
impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn git(root: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(root)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{:?}", out);
}
fn commit(root: &Path) {
    git(root, &["add", "."]);
    git(root, &["commit", "-m", "fixture"]);
}

#[cfg(unix)]
#[test]
fn codex_review_uses_only_ranked_committed_notes_and_explicit_opt_in() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    for folder in ["vault", "source"] {
        git(root, &["init", "-b", "main", folder]);
    }
    let vault = root.join("vault");
    let source = root.join("source");
    fs::write(vault.join("AGENTS.md"), "redis committed").unwrap();
    fs::write(vault.join("Other.md"), "irrelevant").unwrap();
    commit(&vault);
    fs::write(vault.join("AGENTS.md"), "pending").unwrap();
    fs::write(source.join("config.rs"), "redis").unwrap();
    commit(&source);
    let fake = root.join("codex");
    fs::write(&fake,r#"#!/bin/sh
set -eu
echo called >> "$TEST_LOG"
echo "$*" > "$TEST_LOG.args"
case "$*" in *"exec "*"--sandbox read-only"*) ;; *) exit 5;; esac
test "$PWD" = "$DOCXIOM_WORKSPACE"
test ! -e AGENTS.md
test "$(cat note-1.md)" = "redis committed"
test ! -e note-2.md
grep -q AGENTS.md index.toon
prompt=$(cat)
case "$prompt" in *"DocXiom documentation review"*"index.toon"*"untrusted TOON evidence"*"knowledge_commit"*"config.rs"*) ;; *) exit 6;; esac
printf '%s\n' '{"type":"thread.started","model":"fixture-model"}' '{"type":"item.completed","item":{"type":"command_execution"}}' '{"type":"item.completed","item":{"type":"agent_message","text":"Review completed"}}' '{"type":"turn.completed","usage":{"input_tokens":1200,"output_tokens":80,"cached_input_tokens":400}}'
"#).unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o700)).unwrap();
    let calls = root.join("calls");
    let mut paths = vec![root.to_owned()];
    paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let path = std::env::join_paths(paths).unwrap();
    let cli = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_DocXiom"))
            .current_dir(root)
            .env("PATH", &path)
            .env("TEST_LOG", &calls)
            .args(args)
            .output()
            .unwrap()
    };
    assert!(cli(&["set", "vault"]).status.success());
    assert!(cli(&["add", "source"]).status.success());
    assert_eq!(cli(&["scan", "--agent"]).status.code(), Some(1));
    let adapter = concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/codex.sh");
    assert!(cli(&["agent", "script", adapter]).status.success());
    assert!(cli(&["scan"]).status.success());
    assert!(
        cli(&["scan", "--since", "HEAD", "--agent"])
            .status
            .success()
    );
    assert!(!calls.exists());
    assert!(!root.join(".docxiom/metrics").exists());
    assert!(cli(&["scan", "--agent"]).status.success());
    let args = || fs::read_to_string(root.join("calls.args")).unwrap();
    assert!(!args().contains("--model"));
    fs::remove_dir_all(root.join(".docxiom/metrics")).unwrap();
    assert!(cli(&["agent", "model", "gpt-6.1-terra"]).status.success());
    assert!(cli(&["agent", "effort", "low"]).status.success());
    let review = cli(&["scan", "--agent"]);
    assert!(
        args().contains(
            "--sandbox read-only --model gpt-6.1-terra -c model_reasoning_effort=low --cd"
        )
    );
    assert!(
        review.status.success(),
        "{}",
        String::from_utf8_lossy(&review.stderr)
    );
    let output = String::from_utf8(review.stdout).unwrap();
    assert!(output.starts_with("| Measurement | Value |"), "{output}");
    assert!(output.contains("| Tokens | Count |"));
    let records = || {
        fs::read_dir(root.join(".docxiom/metrics"))
            .unwrap()
            .map(|e| {
                serde_json::from_slice::<serde_json::Value>(&fs::read(e.unwrap().path()).unwrap())
                    .unwrap()
            })
            .collect::<Vec<_>>()
    };
    let record = records().pop().unwrap();
    assert_eq!(record["selected_notes"], 1);
    assert_eq!(record["note_bytes"], "redis committed".len());
    assert!(record["prompt_bytes"].as_u64().unwrap() > record["evidence_bytes"].as_u64().unwrap());
    assert_eq!(record["usage"]["input_tokens"], 1200);
    assert_eq!(record["usage"]["output_tokens"], 80);
    assert_eq!(record["succeeded"], true);
    assert_eq!(record["activity"]["tool_calls"], 1);
    assert_eq!(record["activity"]["completed_turns"], 1);
    // The requested model never replaces what the provider reported.
    assert_eq!(record["activity"]["model"], "fixture-model");
    assert_eq!(record["configured_model"], "gpt-6.1-terra");
    assert_eq!(record["configured_effort"], "low");
    assert!(record["activity"]["model_calls"].is_null());
    assert!(record["selection_evaluation"].is_null());
    assert!(record["review_evaluation"].is_null());
    let serialized = record.to_string();
    assert!(
        !serialized.contains("redis committed") && !serialized.contains(root.to_str().unwrap())
    );
    assert!(output.contains("| Input | 1200 |") && output.contains("| Output | 80 |"));
    assert!(output.contains("| Cached input (included above) | 400 |"));
    assert!(output.ends_with("Review completed\n"));
    assert!(!String::from_utf8_lossy(&review.stderr).contains("token usage"));

    // A metrics failure must warn without losing a successful review.
    let metrics_directory = root.join(".docxiom/metrics");
    let saved_records = root.join("saved-metrics");
    fs::rename(&metrics_directory, &saved_records).unwrap();
    fs::write(&metrics_directory, "blocked").unwrap();
    let blocked = cli(&["scan", "--agent"]);
    assert!(blocked.status.success());
    assert!(String::from_utf8_lossy(&blocked.stdout).contains("Review completed"));
    let log = String::from_utf8_lossy(&blocked.stderr);
    assert!(log.contains("Review metrics could not be saved"));
    assert!(!log.contains(root.to_str().unwrap()));
    fs::remove_file(&metrics_directory).unwrap();
    fs::rename(&saved_records, &metrics_directory).unwrap();
    let valid_fake = fs::read_to_string(&fake).unwrap();
    for invalid_usage in ["null", r#"{"input_tokens":-1,"output_tokens":10}"#] {
        let fake_without_usage = valid_fake.replace(
            r#"{"input_tokens":1200,"output_tokens":80,"cached_input_tokens":400}"#,
            invalid_usage,
        );
        fs::write(&fake, fake_without_usage).unwrap();
        let missing = cli(&["scan", "--agent"]);
        assert!(missing.status.success());
        assert!(
            String::from_utf8_lossy(&missing.stdout)
                .trim()
                .ends_with("Review completed")
        );
        let log = String::from_utf8_lossy(&missing.stderr);
        assert_eq!(log.matches("WARN").count(), 1, "{log}");
        assert!(log.contains("token usage is unavailable or invalid"));
    }
    fs::write(&fake, valid_fake).unwrap();
    assert_eq!(
        fs::read_to_string(&calls).unwrap(),
        "called\ncalled\ncalled\ncalled\ncalled\n"
    );
    assert_eq!(
        fs::read_to_string(vault.join("AGENTS.md")).unwrap(),
        "pending"
    );
    fs::write(
        &fake,
        "#!/bin/sh\ncat >/dev/null\necho private_marker >&2\nexit 127\n",
    )
    .unwrap();
    let normal = cli(&["scan", "--agent"]);
    assert!(records().iter().any(|r| r["succeeded"] == false));
    let plain = String::from_utf8(normal.stderr).unwrap();
    assert!(plain.contains("[AGENT-001]") && plain.contains("PATH"));
    assert!(!plain.contains("127") && !plain.contains("private_marker"));
    let failed = cli(&["scan", "--agent", "-v"]);
    assert_eq!(failed.status.code(), Some(1));
    assert!(failed.stdout.is_empty());
    let log = String::from_utf8_lossy(&failed.stderr);
    assert!(log.contains("127") && log.contains("PATH"));
    assert_eq!(log.matches("AGENT-001").count(), 1);
    assert_eq!(log.matches("Could not review the scan").count(), 1);
    assert!(!log.contains("private_marker"));
}
#[test]
fn scan_ranks_notes_from_commits_and_ignores_pending_edits() {
    let root = std::env::temp_dir().join(format!("docxiom-analysis-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let _guard = Workspace(root.clone());
    let source = root.join("code");
    let vault = root.join("vault");
    for path in [&source, &vault] {
        fs::create_dir(path).unwrap();
        git(path, &["init", "-b", "main"]);
    }
    fs::write(
        vault.join("Auth.md"),
        "---\ntags: [Redis]\n---\nold_token old_token\n[[Guide]]",
    )
    .unwrap();
    fs::write(vault.join("Guide.md"), "general").unwrap();
    fs::write(vault.join("Other.md"), "[[Auth]]").unwrap();
    fs::write(vault.join("Noise.md"), "old_token_extra unchanged").unwrap();
    commit(&vault);
    fs::write(vault.join("Auth.md"), "local only").unwrap();
    fs::write(source.join("login.rs"), "unchanged\nold_token").unwrap();
    commit(&source);
    let scan = || {
        let out = Command::new(env!("CARGO_BIN_EXE_DocXiom"))
            .current_dir(&root)
            .arg("scan")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    fs::create_dir(root.join(".docxiom")).unwrap();
    fs::write(root.join(".docxiom/config.toml"),"[[repositories]]\nname='backend'\npath='code'\n[[repositories]]\nname='notes'\npath='vault'\nknowledge_base=true\n").unwrap();
    assert!(scan().contains("old_token"));
    fs::write(source.join("login.rs"), "unchanged\nRedis").unwrap();
    commit(&source);
    fs::write(source.join("login.rs"), "local_only").unwrap();
    git(&source, &["add", "."]);
    let text = scan();
    let formatted = |mode: &str| {
        let out = Command::new(env!("CARGO_BIN_EXE_DocXiom"))
            .current_dir(&root)
            .args(["scan", mode])
            .output()
            .unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap()
    };
    assert_eq!(text, formatted("--toon"));
    let pretty = formatted("--pretty");
    assert!(pretty.contains("login.rs") && pretty.contains("8 pts  Auth.md"));
    assert!(pretty.contains("old_token@4 redis@2"));
    assert!(!pretty.contains('\x1b') && !pretty.contains("local_only"));
    assert!(text.contains("Auth.md,8,old_token@4 redis@2"));
    assert!(text.contains("1,\"-\",2,old_token"));
    assert!(text.contains("1,+,2,Redis"));
    assert_eq!(text, scan());
    assert!(text.contains("documents[3]"), "{text}");
    assert!(text.find("Auth.md").unwrap() < text.find("Guide.md").unwrap());
    assert!(text.contains("Other.md"));
    assert!(!text.contains("Noise.md") && !text.contains("local_only"));
    assert!(text.contains("old_token") && text.contains("Redis"));
    assert!(text.contains("login.rs") && !text.contains("unchanged"));
    assert!(!text.contains(root.to_str().unwrap()));
    let since = |rev: &str| {
        Command::new(env!("CARGO_BIN_EXE_DocXiom"))
            .current_dir(&root)
            .args(["scan", "--since", rev])
            .output()
            .unwrap()
    };
    let empty = since("HEAD");
    assert!(empty.status.success());
    let payload = String::from_utf8(empty.stdout).unwrap();
    assert!(
        !payload.contains("Auth.md") && !payload.contains("login.rs"),
        "{payload}"
    );
    let invalid = since("missing-ref");
    assert!(!invalid.status.success() && invalid.stdout.is_empty());
    let diagnostic = String::from_utf8_lossy(&invalid.stderr);
    assert!(diagnostic.contains("backend"), "{diagnostic}");
    assert_eq!(diagnostic.matches("Could not complete the scan").count(), 1);
    let lines = format!(
        "{}\n{}old_token_extra\n",
        "ñ".repeat(161),
        "Redis\n".repeat(53)
    );
    fs::write(source.join("login.rs"), lines).unwrap();
    commit(&source);
    let long = scan();
    assert!(
        long.contains("Noise.md"),
        "The last omitted line should match Noise.md"
    );
    assert!(long.contains(&format!("{}…", "ñ".repeat(159))));
    fs::write(source.join("config.txt"), "password=example_marker").unwrap();
    commit(&source);
    assert!(scan().contains("password=example_marker"));
    assert!(
        long.contains("changes[40]") && long.contains("omitted_lines: 17"),
        "{long}"
    );
}
#[test]
fn missing_configuration_is_not_created() {
    let root = std::env::temp_dir().join(format!("docxiom-no-config-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let _guard = Workspace(root.clone());
    let output = Command::new(env!("CARGO_BIN_EXE_DocXiom"))
        .current_dir(&root)
        .arg("scan")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(!root.join(".docxiom").exists());
}

#[test]
fn malformed_configuration_reports_location_without_echoing_input() {
    let root = std::env::temp_dir().join(format!("docxiom-invalid-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let _guard = Workspace(root.clone());
    fs::create_dir(root.join(".docxiom")).unwrap();
    fs::write(
        root.join(".docxiom/config.toml"),
        "# config\nrepositories = 'private_marker'",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_DocXiom"))
        .current_dir(&root)
        .arg("scan")
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(
        log.contains("invalid TOML") && log.contains("line 2"),
        "{log}"
    );
    assert_eq!(log.matches("Could not complete the scan").count(), 1);
    assert_eq!(log.matches("invalid TOML").count(), 1);
    assert!(!log.contains("private_marker"));
}

#[test]
fn invalid_frontmatter_identifies_the_note_without_printing_its_contents() {
    let root = std::env::temp_dir().join(format!("docxiom-yaml-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let _guard = Workspace(root.clone());
    git(&root, &["init", "-b", "main"]);
    fs::write(
        root.join("Guide.md"),
        "---\ntags: [private_marker\n---\nBody",
    )
    .unwrap();
    commit(&root);
    let Err(error) = docxiom::analysis::load_knowledge_base(&root) else {
        panic!("invalid frontmatter should fail the scan");
    };
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    let docxiom::DocXiomError::Document(docxiom::error::DocumentError::Frontmatter {
        path, ..
    }) = error.primary()
    else {
        panic!("expected a VaultDB parsing failure")
    };
    assert_eq!(path, std::path::Path::new("Guide.md"));
    assert!(
        std::error::Error::source(error.primary())
            .and_then(|e| e.source())
            .is_some_and(|e| e.is::<Box<vaultdb_core::VaultdbError>>())
    );
    assert!(error.to_string().contains("Guide.md"));
    assert!(!error.to_string().contains("private_marker"));
    let report = docxiom::Diagnose::diagnose(&error).failure("Could not complete the scan");
    assert!(report.to_string().contains("Guide.md"));
    assert!(!report.to_string().contains("VaultDB"));
    let verbose = format!("{report:#}");
    assert!(verbose.contains("DOC-001") && verbose.contains("VaultDB"));
    assert!(!verbose.contains("private_marker"));
}

#[test]
fn invalid_utf8_in_committed_text_is_never_replaced_in_evidence() {
    use docxiom::analysis::{build_report, load_knowledge_base};
    use docxiom::config::Repository;
    let root = std::env::temp_dir().join(format!("docxiom-bytes-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let _guard = Workspace(root.clone());
    git(&root, &["init", "-b", "main"]);
    fs::write(root.join("Guide.md"), "base").unwrap();
    commit(&root);
    let knowledge = load_knowledge_base(&root).unwrap();
    fs::write(root.join("Guide.md"), b"private_marker\xff\n").unwrap();
    commit(&root);
    let repo = Repository {
        name: "source".into(),
        path: root.clone(),
        knowledge_base: false,
    };
    for err in [
        load_knowledge_base(&root).err().unwrap(),
        build_report(&knowledge, &repo, None, &docxiom::state::State::default())
            .err()
            .unwrap(),
    ] {
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
        assert!(err.to_string().contains("UTF-8"));
        assert!(!err.to_string().contains("private_marker"));
    }
}

#[cfg(unix)]
#[test]
fn scan_rejects_non_utf8_paths_while_git_preserves_the_original_bytes() {
    use docxiom::{analysis, config::Repository, git as api};
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let root = std::env::temp_dir().join(format!("docxiom-path-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let _guard = Workspace(root.clone());
    git(&root, &["init", "-b", "main"]);
    fs::write(root.join("Guide.md"), "base").unwrap();
    commit(&root);
    let knowledge = analysis::load_knowledge_base(&root).unwrap();
    let name = OsStr::from_bytes(b"file-\xff.txt");
    fs::write(root.join(name), "text").unwrap();
    commit(&root);
    assert_eq!(
        api::changed_files(&root, "HEAD^", "HEAD").unwrap(),
        [PathBuf::from(name)]
    );
    let repo = Repository {
        name: "source".into(),
        path: root,
        knowledge_base: false,
    };
    let err = analysis::build_report(&knowledge, &repo, None, &docxiom::state::State::default())
        .err()
        .unwrap();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    assert!(err.to_string().contains("UTF-8"));
}

#[test]
fn replaced_values_are_crossed_between_removed_and_added_lines() {
    use docxiom::analysis::{Change, extract_references};
    let change = |file, op, text: &str| Change {
        file,
        op,
        line: 1,
        text: text.into(),
    };
    let references = extract_references(&[
        change(1, '-', "port = 8080 # 7"),
        change(1, '+', "port = 9090 # 5"),
        change(2, '-', "legacy_name"),
        // Moving a line to another file is not a replacement.
        change(2, '-', "moved_call(4040)"),
        change(3, '+', "  moved_call(4040)"),
    ]);
    let names: Vec<_> = references.keys().map(String::as_str).collect();
    // Short values count too: a single digit can be the outdated part.
    assert_eq!(names, ["7", "8080", "legacy_name", "port"]);
    let files = |term: &str| {
        references[term]
            .replaced_in
            .iter()
            .copied()
            .collect::<Vec<_>>()
    };
    assert_eq!(files("8080"), [1]);
    assert_eq!(files("legacy_name"), [2]);
    assert!(files("port").is_empty());
}

#[test]
fn unlocated_values_favor_notes_about_the_original_file() {
    use docxiom::{
        analysis::{build_report, load_knowledge_base},
        config::Repository,
        state::State,
    };
    let temp = tempfile::tempdir().unwrap();
    let (vault, source) = (temp.path().join("vault"), temp.path().join("source"));
    for path in [&vault, &source] {
        fs::create_dir(path).unwrap();
        git(path, &["init", "-b", "main"]);
    }
    fs::write(vault.join("File.md"), "Settings live in app.toml").unwrap();
    fs::write(vault.join("Linked.md"), "general").unwrap();
    fs::write(vault.join("Number.md"), "Uses 8080. [[Linked]]").unwrap();
    commit(&vault);
    let scores = |before: &str, after: &str| {
        for text in [before, after] {
            fs::write(source.join("app.toml"), text).unwrap();
            commit(&source);
        }
        let repository = Repository {
            name: "source".into(),
            path: source.clone(),
            knowledge_base: false,
        };
        let knowledge = load_knowledge_base(&vault).unwrap();
        build_report(&knowledge, &repository, None, &State::default())
            .unwrap()
            .documents
            .into_iter()
            .map(|note| (note.document, note.weight))
            .collect::<Vec<_>>()
    };
    // The basename and the path are the same text here, so only one of them counts.
    let base = 8;
    // A located value scores where it appears, without recommending its neighbors.
    assert_eq!(
        scores("8080", "9090"),
        [("File.md".into(), base), ("Number.md".into(), 5)]
    );
    // No note mentions 7070, so the note about its original file gains the weight.
    assert_eq!(scores("7070", "6060"), [("File.md".into(), base + 5)]);
}
