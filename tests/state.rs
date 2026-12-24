//! Check progress persistence, base selection and privacy with disposable repositories.
#![cfg(unix)]
use docxiom::{
    DocXiomError,
    error::StateError,
    state::{Progress, State},
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

fn git(root: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(root)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
        ])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn commit(root: &Path, file: &str) -> String {
    fs::write(root.join(file), format!("{file} redis\n")).unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-m", file]);
    git(root, &["rev-parse", "HEAD"])
}

/// A vault and a source on `main` with the commits A, B and C.
struct Fixture {
    dir: tempfile::TempDir,
    source: PathBuf,
    commits: Vec<String>,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for name in ["vault", "source"] {
            git(root, &["init", "-b", "main", name]);
        }
        commit(&root.join("vault"), "Guide.md");
        let source = fs::canonicalize(root.join("source")).unwrap();
        let commits = ["a.rs", "b.rs", "c.rs"].map(|f| commit(&source, f)).into();
        let fixture = Self {
            dir,
            source,
            commits,
        };
        for args in [["set", "vault"], ["add", "source"]] {
            assert!(fixture.run(&args).status.success());
        }
        fixture
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_DocXiom"))
            .current_dir(self.dir.path())
            .env("NO_COLOR", "1")
            .args(args)
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    /// Require one complete diagnostic without private paths or values.
    fn failure(&self, args: &[&str]) -> String {
        let out = self.run(args);
        let log = String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.code(), Some(1), "{log}");
        assert!(out.stdout.is_empty());
        assert_eq!(log.matches("ERROR [").count(), 1, "{log}");
        let reason = log.find("  Reason\n").unwrap();
        assert!(reason < log.find("  Solution\n").unwrap());
        assert!(!log.contains("private_marker"), "{log}");
        assert!(!log.contains(self.dir.path().to_str().unwrap()), "{log}");
        log
    }

    fn state(&self) -> PathBuf {
        self.dir.path().join(".docxiom/state.toml")
    }

    fn entry(&self, commit: &str) -> Progress {
        Progress {
            repository: self.source.clone(),
            branch: "main".into(),
            last_processed_commit: commit.into(),
        }
    }

    fn write(&self, commit: &str) {
        let repository = self.source.display();
        fs::write(
            self.state(),
            format!("[[sources]]\nrepository = '{repository}'\nbranch = 'main'\nlast_processed_commit = '{commit}'\n"),
        )
        .unwrap();
    }
}

#[test]
fn scan_covers_every_commit_since_saved_progress_without_writing_it() {
    let f = Fixture::new();
    let first = f.ok(&["scan", "--pretty"]);
    assert!(first.contains("latest commit only"));
    assert!(first.contains("c.rs") && !first.contains("b.rs"));
    assert!(!f.state().exists());

    // An empty file is valid before the first integration.
    fs::write(f.state(), "").unwrap();
    assert!(f.ok(&["scan", "--toon"]).contains("first_parent"));

    f.write(&f.commits[0]);
    let before = fs::read(f.state()).unwrap();
    for _ in 0..2 {
        let report = f.ok(&["scan", "--pretty"]);
        assert!(report.contains("since last processed commit"));
        assert!(report.contains("b.rs") && report.contains("c.rs"));
        assert!(!report.contains("a.rs"));
    }
    let explicit = f.ok(&["scan", "--since", "HEAD^", "--pretty"]);
    assert!(explicit.contains("from --since") && !explicit.contains("b.rs"));
    assert_eq!(fs::read(f.state()).unwrap(), before);

    f.write(&f.commits[2]);
    assert!(
        f.ok(&["scan", "--pretty"])
            .contains("No committed changes.")
    );
}

#[test]
fn reports_identify_the_source_without_disclosing_its_path() {
    let f = Fixture::new();
    let config =
        docxiom::config::DocxiomConfig::read_existing(&f.dir.path().join(".docxiom/config.toml"))
            .unwrap();
    let report = docxiom::analysis::report(&config, None).unwrap();
    assert_eq!(report.sources[0].root, f.source);
    assert!(
        !f.ok(&["scan", "--toon"])
            .contains(f.source.to_str().unwrap())
    );
}

#[test]
fn progress_applies_only_to_its_branch() {
    let f = Fixture::new();
    f.write(&f.commits[0]);
    git(&f.source, &["switch", "-c", "other"]);
    assert!(f.ok(&["scan", "--toon"]).contains("first_parent"));
    git(&f.source, &["switch", "--detach", "main"]);
    assert!(f.ok(&["scan", "--toon"]).contains("first_parent"));
}

#[test]
fn rewritten_history_and_missing_commits_require_review() {
    let f = Fixture::new();
    f.write(&f.commits[2]);
    git(&f.source, &["reset", "--hard", "HEAD^"]);
    commit(&f.source, "d.rs");
    let before = fs::read(f.state()).unwrap();
    let log = f.failure(&["scan"]);
    assert!(log.contains("[STATE-004] Could not complete the scan"));
    assert!(log.contains("Source source") && log.contains("--since"));
    assert!(!log.contains("Technical details"));
    for args in [["-v", "scan"], ["scan", "--verbose"]] {
        assert!(f.failure(&args).contains("ancestry check"));
    }
    assert_eq!(fs::read(f.state()).unwrap(), before);
    f.ok(&["scan", "--since", "HEAD^"]);

    f.write(&"1".repeat(40));
    assert!(f.failure(&["scan"]).contains("STATE-004"));

    // Other Git failures must not be reported as rewritten history.
    fs::rename(&f.source, f.dir.path().join("moved")).unwrap();
    assert!(f.failure(&["scan"]).contains("IO-001"));
}

#[test]
fn invalid_state_stops_the_scan_without_quoting_it() {
    let f = Fixture::new();
    let id = "a".repeat(40);
    let entry = |repository: &str, branch: &str, commit: &str| {
        format!(
            "[[sources]]\nrepository='{repository}'\nbranch='{branch}'\nlast_processed_commit='{commit}'\n"
        )
    };
    let valid = entry("/private_marker", "main", &id);
    for (contents, code, hint) in [
        ("\nbad = private_marker".into(), "STATE-001", "line 2"),
        ("private_marker = 1".into(), "STATE-001", "field names"),
        (
            entry("private_marker", "main", &id),
            "STATE-003",
            "absolute",
        ),
        (entry("/private_marker", " ", &id), "STATE-003", "branch"),
        (
            entry("/private_marker", "main", "abc123"),
            "STATE-003",
            "full commit",
        ),
        (valid.repeat(2), "STATE-003", "one entry"),
    ] {
        fs::write(f.state(), &contents).unwrap();
        for args in [["scan", "-v"], ["-v", "scan"]] {
            let log = f.failure(&args);
            assert!(log.contains(code) && log.contains(hint), "{log}");
        }
        assert!(
            f.failure(&["state", "show"])
                .contains("Could not show the saved progress")
        );
        assert_eq!(fs::read_to_string(f.state()).unwrap(), contents);
    }
    fs::write(f.state(), b"\xff").unwrap();
    assert!(f.failure(&["scan"]).contains("not valid UTF-8"));
    fs::remove_file(f.state()).unwrap();
    fs::create_dir(f.state()).unwrap();
    assert!(f.failure(&["scan"]).contains("IO-011"));
}

#[test]
fn location_is_configurable_from_the_terminal_and_the_file() {
    let f = Fixture::new();
    let config = f.dir.path().join(".docxiom/config.toml");
    let show = f.ok(&["state", "show"]);
    assert!(show.contains(".docxiom/state.toml") && show.contains("No processed commits"));
    assert!(!f.state().exists());

    f.write(&f.commits[0]);
    fs::create_dir(f.dir.path().join("progress")).unwrap();
    f.ok(&["state", "path", "progress/custom.toml"]);
    // Selecting a location neither creates the file nor moves progress.
    let custom = f.dir.path().join("progress/custom.toml");
    assert!(!custom.exists() && f.state().exists());
    assert!(f.ok(&["scan", "--toon"]).contains("first_parent"));
    fs::rename(f.state(), &custom).unwrap();
    assert!(f.ok(&["scan", "--toon"]).contains("last_processed"));
    assert!(f.ok(&["state", "show"]).contains(&f.commits[0]));

    // Other settings must preserve the location.
    f.ok(&["agent", "timeout", "10"]);
    assert!(fs::read_to_string(&config).unwrap().contains("custom.toml"));
    f.ok(&["state", "path", "default"]);
    let raw = fs::read_to_string(&config).unwrap();
    assert!(!raw.contains("custom.toml") && custom.exists());

    fs::write(&config, format!("state = 'progress/custom.toml'\n{raw}")).unwrap();
    assert!(f.ok(&["scan", "--toon"]).contains("last_processed"));
    fs::write(&config, format!("state = ''\n{raw}")).unwrap();
    assert!(f.failure(&["scan"]).contains("CFG-003"));
}

#[test]
fn unusable_locations_leave_the_configuration_unchanged() {
    let f = Fixture::new();
    let config = f.dir.path().join(".docxiom/config.toml");
    let before = fs::read(&config).unwrap();
    fs::write(f.dir.path().join("note.md"), "private_marker").unwrap();
    for (path, code) in [
        ("private_marker/state.toml", "IO-013"),
        ("source", "CFG-006"),
        (".docxiom/config.toml", "CFG-006"),
        ("note.md", "STATE-001"),
    ] {
        let log = f.failure(&["state", "path", path]);
        assert!(
            log.contains(&format!("[{code}] Could not select the state file")),
            "{log}"
        );
        assert_eq!(fs::read(&config).unwrap(), before);
    }
    assert!(f.failure(&["state"]).contains("state --help"));
}

#[test]
fn advance_records_descendants_and_preserves_other_sources() {
    let f = Fixture::new();
    let path = f.state();
    f.write(&f.commits[0]);
    let vault = fs::canonicalize(f.dir.path().join("vault")).unwrap();
    let other = Progress {
        last_processed_commit: git(&vault, &["rev-parse", "HEAD"]),
        repository: vault,
        branch: "main".into(),
    };
    State::advance(&path, std::slice::from_ref(&other)).unwrap();
    State::advance(&path, &[f.entry(&f.commits[2])]).unwrap();
    let state = State::load(&path).unwrap();
    assert_eq!(state.sources(), [f.entry(&f.commits[2]), other]);
    assert!(
        f.ok(&["scan", "--pretty"])
            .contains("No committed changes.")
    );

    // A blocked temporary file proves that repeated progress does not write.
    let temporary = path.with_extension("toml.tmp");
    fs::write(&temporary, "occupied").unwrap();
    State::advance(&path, &[f.entry(&f.commits[2])]).unwrap();
    commit(&f.source, "d.rs");
    let next = f.entry(&git(&f.source, &["rev-parse", "HEAD"]));
    let err = State::advance(&path, std::slice::from_ref(&next)).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(State::load(&path).unwrap(), state);
    fs::remove_file(&temporary).unwrap();
    State::advance(&path, &[next]).unwrap();
    assert!(!temporary.exists());
}

#[test]
fn advance_rejects_unrelated_history_without_partial_progress() {
    let f = Fixture::new();
    let path = f.state();
    f.write(&f.commits[1]);
    let before = fs::read(&path).unwrap();

    let backwards = State::advance(&path, &[f.entry(&f.commits[0])]).unwrap_err();
    assert!(matches!(
        backwards,
        DocXiomError::State(StateError::Diverged)
    ));

    git(&f.source, &["switch", "-c", "other"]);
    let foreign = commit(&f.source, "other.rs");
    // The first entry is valid. The second one must stop the whole update.
    let batch = [f.entry(&f.commits[2]), f.entry(&foreign)];
    let outside = State::advance(&path, &batch).unwrap_err();
    assert!(matches!(
        outside,
        DocXiomError::State(StateError::OutsideBranch)
    ));

    let short = State::advance(&path, &[f.entry(&foreign[..8])]).unwrap_err();
    assert!(matches!(short, DocXiomError::State(StateError::Invalid(_))));
    assert_eq!(fs::read(&path).unwrap(), before);
}
