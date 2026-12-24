//! Run complete integrations on disposable repositories with simulated agents.
#![cfg(unix)]

mod sandbox;

use docxiom::{Diagnose, Result, config::DocxiomConfig, state::State, workflow};
use sandbox::{
    agent::{Fixture, score},
    read_notes, scenarios,
};
use std::{
    fs,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

const SOLVE: &str = "decide solve";
/// Fail if DocXiom starts the agent.
const FORBIDDEN: &str = "exit 9";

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
    assert!(out.status.success(), "{args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

struct Repositories {
    f: Fixture,
    docs: PathBuf,
    source: PathBuf,
    settings: PathBuf,
}

impl Repositories {
    fn new(f: Fixture) -> Self {
        let root = fs::canonicalize(f.temp.path().join("root")).unwrap();
        Self {
            docs: root.join("docs"),
            source: root.join("source"),
            settings: root.join(".docxiom"),
            f,
        }
    }

    fn named(name: &str) -> Self {
        Self::new(Fixture::named(name))
    }

    /// Integrate and check that the user's branch, index and files stay the same.
    fn integrate(&self, body: &str) -> Result<workflow::Integration> {
        self.integrate_with(&self.f.config(body))
    }

    fn integrate_with(&self, config: &DocxiomConfig) -> Result<workflow::Integration> {
        let user = || {
            (
                git(&self.docs, &["symbolic-ref", "HEAD"]),
                git(&self.docs, &["rev-parse", "HEAD"]),
                git(&self.docs, &["status", "--porcelain"]),
                read_notes(&self.docs),
            )
        };
        let before = user();
        let result = workflow::integrate(config);
        assert_eq!(user(), before);
        result
    }

    fn fails(&self, body: &str, code: &str) -> String {
        let Err(error) = self.integrate(body) else {
            panic!("expected {code}")
        };
        let report = error.diagnose().failure("Could not integrate");
        assert_eq!(report.code.to_string(), code);
        let text = format!("{report:#}");
        assert!(report.reason.is_some() && report.solution.is_some());
        assert!(
            !text.contains(self.docs.parent().unwrap().to_str().unwrap()),
            "{text}"
        );
        text
    }

    fn tip(&self) -> String {
        git(&self.docs, &["rev-parse", "integrate"])
    }

    fn progress(&self) -> Option<String> {
        let state = State::load(&self.settings.join("state.toml")).unwrap();
        state
            .last_processed(&self.source, "main")
            .map(str::to_owned)
    }

    fn commit(&self, root: &Path, file: &str, text: &str) -> String {
        fs::write(root.join(file), text).unwrap();
        git(root, &["add", "--", file]);
        git(root, &["commit", "-qm", "change"]);
        git(root, &["rev-parse", "HEAD"])
    }

    fn published(&self, note: &str) -> String {
        git(&self.docs, &["show", &format!("integrate:{note}")])
    }
}

#[test]
fn every_scenario_is_published_once_for_review() {
    for (name, case) in scenarios() {
        let r = Repositories::new(Fixture::new(&name, case));
        let user = git(&r.docs, &["rev-parse", "HEAD"]);
        let result = r.integrate(SOLVE).unwrap();

        // Score the published branch, not the values returned by the workflow.
        let after = read_notes(&r.settings.join("worktree"));
        let result_score = score(&r.f.case, &r.f.vault, &after);
        assert!(
            result_score.missed.is_empty() && result_score.unexpected.is_empty(),
            "{name}"
        );
        assert_eq!(
            git(&r.settings.join("worktree"), &["rev-parse", "HEAD"]),
            r.tip()
        );
        assert_eq!(
            result.commit.is_some(),
            !r.f.case.relevant.is_empty(),
            "{name}"
        );
        match &result.commit {
            Some(commit) => assert_eq!(*commit, r.tip()),
            None => assert_eq!(user, r.tip()),
        }
        assert_eq!(r.progress(), Some(git(&r.source, &["rev-parse", "HEAD"])));

        // Without new commits the agent must not start again.
        let tip = r.tip();
        let again = r.integrate(FORBIDDEN).unwrap();
        assert!(again.commit.is_none() && again.proposal.metrics.is_none());
        assert_eq!(r.tip(), tip);

        // The user can accept the result with a normal merge.
        git(&r.docs, &["merge", "-q", "integrate"]);
        assert_eq!(read_notes(&r.docs), after);
        r.integrate(FORBIDDEN).unwrap();
    }
}

#[test]
fn commit_messages_trace_sources_and_bound_agent_text() {
    let r = Repositories::named("service-port");
    let reason = format!(
        "{SOLVE} | sed 's/Simulated/line\\\\nInjected-Trailer: x {}/g'",
        "y".repeat(400)
    );
    r.integrate(&reason).unwrap();
    let message = git(&r.docs, &["log", "-1", "--format=%B", "integrate"]);
    let tip = git(&r.source, &["rev-parse", "--short=10", "HEAD"]);
    assert!(message.contains(&format!("..{tip}")) && message.contains("- Despliegue.md: line "));
    assert!(
        message
            .lines()
            .all(|l| l.chars().count() <= 300 && !l.starts_with("Injected"))
    );
}

#[test]
fn rejected_edits_keep_the_branch_and_progress_for_a_retry() {
    let r = Repositories::named("service-port");
    r.fails("decide yes", "EDIT-004");
    r.fails("exit 3", "AGENT-001");
    assert_eq!(r.tip(), git(&r.docs, &["rev-parse", "HEAD"]));
    assert_eq!(r.progress(), None);
    assert!(r.integrate(SOLVE).unwrap().commit.is_some());
}

#[test]
fn pending_proposals_and_new_user_notes_are_combined() {
    let r = Repositories::named("service-port");
    r.integrate(SOLVE).unwrap();
    let first = r.tip();
    // The user has not merged the proposal and keeps working on both repositories.
    let note = format!("{}\nNota propia.\n", r.f.vault["Glosario.md"]);
    let user = r.commit(&r.docs, "Glosario.md", &note);
    let config = fs::read_to_string(r.source.join("config/app.toml")).unwrap();
    let source = r.commit(
        &r.source,
        "config/app.toml",
        &config.replace("9090", "7070"),
    );

    let update = "decide updated";
    r.integrate(update).unwrap();
    for ancestor in [&first, &user] {
        git(
            &r.docs,
            &["merge-base", "--is-ancestor", ancestor, "integrate"],
        );
    }
    assert!(r.published("Despliegue.md").contains("7070"));
    assert!(r.published("Glosario.md").contains("Nota propia."));
    assert_eq!(r.progress(), Some(source));
}

#[test]
fn conflicting_user_notes_stop_before_the_agent() {
    let r = Repositories::named("service-port");
    r.integrate(SOLVE).unwrap();
    let (tip, progress) = (r.tip(), r.progress());
    let note = r.f.vault["Despliegue.md"].replace("8080", "1234");
    r.commit(&r.docs, "Despliegue.md", &note);
    r.commit(&r.source, "config/app.toml", "port = 1234\n");
    r.fails(FORBIDDEN, "INT-002");
    assert_eq!((r.tip(), r.progress()), (tip, progress));
    assert_eq!(
        git(&r.settings.join("worktree"), &["status", "--porcelain"]),
        ""
    );

    // Follow the suggested recovery.
    let merge = ["merge", "-q", "-X", "ours", "integrate"];
    git(&r.docs, &merge);
    r.integrate("decide no").unwrap();
    assert!(r.published("Despliegue.md").contains("1234"));
}

#[test]
fn unsafe_states_stop_before_the_agent() {
    let r = Repositories::named("service-port");
    git(&r.source, &["switch", "-q", "--detach"]);
    r.fails(FORBIDDEN, "INT-003");
    // Input problems are found before creating branches or worktrees.
    assert_eq!(
        git(&r.docs, &["branch", "--format=%(refname:short)"]),
        "main"
    );
    git(&r.source, &["switch", "-q", "main"]);

    git(&r.docs, &["switch", "-qc", "integrate"]);
    r.fails(FORBIDDEN, "INT-004");
    git(&r.docs, &["switch", "-q", "main"]);

    let lock = fs::File::create(r.settings.join("integrate.lock")).unwrap();
    lock.lock().unwrap();
    r.fails(FORBIDDEN, "INT-008");
    drop(lock);

    r.integrate(SOLVE).unwrap();
    let worktree = r.settings.join("worktree");
    fs::write(worktree.join("Glosario.md"), "private_marker").unwrap();
    assert!(!r.fails(FORBIDDEN, "INT-001").contains("private_marker"));
    git(&worktree, &["restore", "."]);
    r.integrate(FORBIDDEN).unwrap();

    // A different knowledge base must not reuse the worktree.
    let other = r.docs.with_file_name("other");
    git(&r.docs, &["clone", "-q", ".", other.to_str().unwrap()]);
    let mut config = r.f.config(FORBIDDEN);
    config.git_knowledge_database = Some(other);
    let error = r.integrate_with(&config).err().unwrap();
    assert_eq!(error.diagnose().code.to_string(), "INT-006");
}

#[test]
fn source_changes_during_the_run_are_handled_by_their_history() {
    let r = Repositories::named("service-port");
    let analyzed = git(&r.source, &["rev-parse", "HEAD"]);
    let source = r.source.display();
    // Agents never change sources. This simulates the user working meanwhile.
    let user = |command: &str| format!("(cd '{source}' && {command}) >/dev/null 2>&1\n{SOLVE}");
    r.fails(&user("git reset -q --hard HEAD^"), "STATE-005");
    assert_eq!(r.tip(), git(&r.docs, &["rev-parse", "HEAD"]));
    assert_eq!(r.progress(), None);
    git(&r.source, &["reset", "-q", "--hard", &analyzed]);

    let commit = "git -c user.name=T -c user.email=t@example.invalid -c commit.gpgsign=false commit -q --allow-empty -m new";
    r.integrate(&user(commit)).unwrap();
    // The new commit stays pending for the next run.
    assert_eq!(r.progress(), Some(analyzed.clone()));
    assert_ne!(git(&r.source, &["rev-parse", "HEAD"]), analyzed);
}

#[test]
fn a_moved_branch_or_failed_progress_is_recovered_by_running_again() {
    let r = Repositories::named("service-port");
    let docs = r.docs.display();
    let tree = "$(git commit-tree -p integrate -m other 'integrate^{tree}')";
    let race = format!(
        "(cd '{docs}' && export GIT_AUTHOR_NAME=T GIT_AUTHOR_EMAIL=t@example.invalid GIT_COMMITTER_NAME=T GIT_COMMITTER_EMAIL=t@example.invalid && git update-ref refs/heads/integrate \"{tree}\")\n{SOLVE}"
    );
    r.fails(&race, "INT-005");
    assert_eq!(r.progress(), None);

    // The committed edits are reused, so the agent has nothing left to change.
    let temporary = r.settings.join("state.toml.tmp");
    fs::write(&temporary, "occupied").unwrap();
    r.fails(SOLVE, "INT-007");
    assert!(r.published("Despliegue.md").contains("9090"));
    assert_eq!(r.progress(), None);
    fs::remove_file(temporary).unwrap();
    assert!(r.integrate(SOLVE).unwrap().commit.is_none());
    assert!(r.progress().is_some());
}

#[test]
fn the_command_explains_the_result_and_the_next_step() {
    let r = Repositories::named("service-port");
    r.f.config("decide solve | jq '(.changes[].review)=true'");
    let cli = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_DocXiom"))
            .current_dir(r.docs.parent().unwrap())
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let script = r.f.temp.path().join("agent.sh");
    cli(&["agent", "script", script.to_str().unwrap()]);
    let output = cli(&["integrate"]);
    assert!(output.contains("updated    Despliegue.md") && output.contains("Simulated"));
    assert!(output.contains("unchanged") && output.contains("| Input | 900 |"));
    assert!(output.contains("git merge integrate"));
    assert!(
        output
            .split_once("Needs review")
            .unwrap()
            .1
            .contains("Autenticación.md")
    );
    assert!(cli(&["integrate"]).contains("No documentation changes were needed"));
    assert!(cli(&["scan", "--pretty"]).contains("since last processed commit"));
}

/// Start `run`, wait for a line on stderr, press Ctrl+C and collect the output.
fn interrupted_run(r: &Repositories, ready: impl Fn(&str) -> bool) -> std::process::Output {
    let log = r.f.temp.path().join("run.log");
    let child = Command::new(env!("CARGO_BIN_EXE_DocXiom"))
        .current_dir(r.docs.parent().unwrap())
        .arg("run")
        .stdout(std::process::Stdio::piped())
        .stderr(fs::File::create(&log).unwrap())
        .process_group(0)
        .spawn()
        .unwrap();
    let started = Instant::now();
    while !ready(&fs::read_to_string(&log).unwrap()) {
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "run did not start"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    // Like a terminal, signal the complete group.
    let group = format!("-{}", child.id());
    let signal = Command::new("kill")
        .args(["-INT", "--", &group])
        .status()
        .unwrap();
    assert!(signal.success());
    let mut out = child.wait_with_output().unwrap();
    out.stderr = fs::read(log).unwrap();
    out
}

#[test]
fn run_integrates_and_stops_cleanly_with_ctrl_c() {
    // While waiting for the next cycle.
    let r = Repositories::named("service-port");
    r.f.config(SOLVE);
    let save = |r: &Repositories| {
        let script = r.f.temp.path().join("agent.sh");
        let out = Command::new(env!("CARGO_BIN_EXE_DocXiom"))
            .current_dir(r.docs.parent().unwrap())
            .args(["agent", "script", script.to_str().unwrap()])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
    };
    save(&r);
    let out = interrupted_run(&r, |log| log.contains("Next check in 30 min"));
    assert!(out.status.success(), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stdout).contains("updated    Despliegue.md"));
    assert!(r.published("Despliegue.md").contains("9090"));

    // During an agent call, the cycle finishes and its work is published.
    let r = Repositories::named("service-port");
    let started = r.f.temp.path().join("started");
    r.f.config(&format!("touch '{}'; sleep 1; {SOLVE}", started.display()));
    save(&r);
    let out = interrupted_run(&r, |_| started.exists());
    assert!(out.status.success(), "{out:?}");
    assert!(r.published("Despliegue.md").contains("9090") && r.progress().is_some());

    // A rejected proposal ends the loop instead of paying for it again.
    let r = Repositories::named("service-port");
    r.f.config("decide yes");
    save(&r);
    let out = Command::new(env!("CARGO_BIN_EXE_DocXiom"))
        .current_dir(r.docs.parent().unwrap())
        .arg("run")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let log = String::from_utf8_lossy(&out.stderr);
    assert!(
        log.contains("[EDIT-004] Could not keep the documentation up to date"),
        "{log}"
    );
}

#[test]
fn every_related_note_reaches_the_agent() {
    let r = Repositories::named("service-port");
    for i in 0..30 {
        fs::write(r.docs.join(format!("Extra {i}.md")), "El puerto es 8080.\n").unwrap();
    }
    r.commit(&r.docs, "Extra.md", "El puerto es 8080.\n");
    git(&r.docs, &["add", "."]);
    git(&r.docs, &["commit", "-qm", "extra"]);
    let config = r.f.config("decide no");
    let scan = docxiom::analysis::report(&config, None).unwrap();
    let source = &scan.sources[0];
    assert!(source.documents.len() == 12 && source.omitted_documents >= 19);
    let result = r.integrate_with(&config).unwrap();
    assert_eq!(
        result.proposal.decisions.len(),
        source.documents.len() + source.omitted_documents
    );
}

#[test]
fn new_feature_without_matching_notes_can_create_documentation() {
    let r = Repositories::new(Fixture::new("create-note", Default::default()));
    let tip = git(&r.source, &["rev-parse", "HEAD"]);
    let body = r##"test "$notes" = '[]'
decide no | jq '.changes += [{action:"create",note:"Funciones/Webhooks.md",content:"# Webhooks\n\n/webhooks/reservations",review:false,reason:"New feature"}]'"##;
    let result = r.integrate(body).unwrap();
    assert_eq!(result.proposal.metrics.unwrap().selected_notes, 0);
    assert_eq!(
        r.published("Funciones/Webhooks.md"),
        "# Webhooks\n\n/webhooks/reservations"
    );
    assert_eq!(r.progress(), Some(tip));
    r.integrate(FORBIDDEN).unwrap();
}

#[test]
fn removed_feature_requires_link_repairs_and_review() {
    let r = Repositories::new(Fixture::new("delete-note", Default::default()));
    let delete = r#"decide no | jq --argjson notes "$notes" '($notes[]|select(.path=="Legacy.md").note) as $id | (.changes[]|select(.note==$id).action)="delete"'"#;
    r.fails(delete, "EDIT-006");
    // A Markdown-only backlink is outside the wikilink selection graph.
    r.commit(&r.docs, "Archive.md", "[fax](Legacy.md#Fax)\n");
    let remove_both = format!(r#"{delete} | jq '(.changes[].action)="delete"'"#);
    r.fails(&remove_both, "EDIT-006");
    r.commit(&r.docs, "Archive.md", "Historical record\n");
    assert_eq!(r.progress(), None);
    let repaired = format!(
        r##"{delete} | jq --argjson notes "$notes" '($notes[]|select(.path=="Reference.md").note) as $id | (.changes[]|select(.note==$id)) += {{action:"rewrite",content:"[[Current]]"}} | .changes += [{{note:"Current.md",action:"create",reason:"Replacement",review:false,content:"# Current"}}]'"##
    );
    let result = r.integrate(&repaired).unwrap();
    assert!(
        result
            .proposal
            .decisions
            .iter()
            .any(|d| d.action == workflow::NoteAction::Delete && d.review)
    );
    assert_eq!(r.published("Reference.md"), "[[Current]]");
    assert!(
        git(
            &r.docs,
            &["ls-tree", "--name-only", "integrate", "Legacy.md"]
        )
        .is_empty()
    );
    assert!(r.docs.join("Legacy.md").exists());
}

#[test]
fn unsafe_creations_do_not_publish_or_advance() {
    let r = Repositories::named("service-port");
    let target = r.f.temp.path().join("external");
    fs::create_dir(&target).unwrap();
    r.commit(&r.docs, ".gitignore", "hidden/\n");
    std::os::unix::fs::symlink(&target, r.docs.join("outside")).unwrap();
    git(&r.docs, &["add", "outside"]);
    git(&r.docs, &["commit", "-qm", "link"]);
    for path in [
        "../private_marker.md",
        "/private_marker.md",
        ".git/config.md",
        "outside/private_marker.md",
        "Glosario.md",
        "x.txt",
        "hidden/foo.md",
        "AGENTS.md",
    ] {
        let body = format!(
            r#"decide solve | jq '.changes += [{{note:"{path}",action:"create",reason:"x",review:false,content:"x"}}]'"#
        );
        r.fails(&body, "EDIT-008");
        assert_eq!(r.progress(), None);
        assert_eq!(r.tip(), git(&r.docs, &["rev-parse", "HEAD"]));
        assert!(!target.join("private_marker.md").exists());
    }
}
