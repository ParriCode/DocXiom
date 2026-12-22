use docxiom::git::{self, RepositoryStatus::*};
use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Repo(PathBuf);

impl Repo {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "docxiom git {}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        let repo = Self(path.canonicalize().unwrap());
        repo.git(&["init", "-b", "main"]);
        repo
    }

    fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .current_dir(&self.0)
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
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }

    fn commit(&self, content: &str) {
        fs::write(self.0.join("note.md"), content).unwrap();
        self.git(&["add", "note.md"]);
        self.git(&["commit", "-m", content]);
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn pending_history_excludes_integrated_commits_even_after_divergence() {
    let repo = Repo::new();
    repo.commit("base");
    repo.git(&["branch", "integrate"]);
    repo.commit("first");
    let first = repo.git(&["rev-parse", "HEAD"]);
    repo.commit("second");
    let second = repo.git(&["rev-parse", "HEAD"]);
    repo.git(&["checkout", "integrate"]);
    repo.git(&["commit", "--allow-empty", "-m", "independent"]);
    assert_eq!(
        git::pending_commits(&repo.0, "integrate", "main").unwrap(),
        [first, second]
    );
    repo.git(&["merge", "--no-edit", "main"]);
    assert!(
        git::pending_commits(&repo.0, "integrate", "main")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn committed_comparisons_ignore_dirty_worktree_and_index() {
    let repo = Repo::new();
    repo.commit("before");
    repo.commit("after");
    fs::write(repo.0.join("note.md"), "staged").unwrap();
    repo.git(&["add", "note.md"]);
    fs::write(repo.0.join("note.md"), "local").unwrap();
    fs::write(repo.0.join("extra"), "untracked").unwrap();
    let diff = String::from_utf8(git::committed_diff(&repo.0, "HEAD~1", "HEAD").unwrap()).unwrap();
    assert!(diff.contains("-before") && diff.contains("+after"));
    assert!(!diff.contains("staged") && !diff.contains("local"));
    assert_eq!(
        git::changed_files(&repo.0, "HEAD~1", "HEAD").unwrap(),
        [PathBuf::from("note.md")]
    );
    assert!(
        git::committed_diff(&repo.0, "HEAD", "HEAD")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn renamed_paths_remain_distinct_and_preserve_whitespace() {
    let repo = Repo::new();
    repo.commit("base");
    let name = "new note.md";
    repo.git(&["mv", "note.md", name]);
    repo.git(&["commit", "-m", "rename"]);
    let mut paths = git::changed_files(&repo.0, "HEAD~1", "HEAD").unwrap();
    paths.sort();
    assert_eq!(paths, [PathBuf::from(name), PathBuf::from("note.md")]);
}

#[test]
fn recheck_detects_moved_branch_even_with_identical_content() {
    let repo = Repo::new();
    repo.commit("base");
    repo.git(&["branch", "integrate"]);
    let id = repo.git(&["rev-parse", "HEAD"]);
    let refs = [("integrate", id.as_str()), ("main", id.as_str())];
    assert!(git::recheck_revisions(&repo.0, &refs).unwrap());
    repo.git(&["commit", "--allow-empty", "-m", "new tip"]);
    assert!(!git::recheck_revisions(&repo.0, &refs).unwrap());
    assert!(
        git::changed_files(&repo.0, "integrate", "main")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn missing_revisions_and_options_are_errors() {
    let repo = Repo::new();
    repo.commit("base");
    let error = git::changed_files(&repo.0, "missing", "HEAD").unwrap_err();
    assert!(
        matches!(error.primary(),docxiom::DocXiomError::Git(docxiom::error::GitError::Command{operation,status,..}) if operation=="rev-parse" && !status.success())
    );
    for bad in ["missing", "--all", "HEAD:note.md"] {
        assert!(git::pending_commits(&repo.0, "main", bad).is_err());
        assert!(git::changed_files(&repo.0, bad, "HEAD").is_err());
        assert!(git::committed_diff(&repo.0, "HEAD", bad).is_err());
        assert!(git::recheck_revisions(&repo.0, &[(bad, "old")]).is_err());
    }
}

#[test]
fn empty_repository_has_a_branch_name_but_no_commit_or_branch_ref() {
    let Repo(ref p) = Repo::new();
    assert_eq!(git::current_branch(p).unwrap().as_deref(), Some("main"));
    assert_eq!(git::head_commit(p).unwrap(), None);
    assert!(git::list_branches(p).unwrap().is_empty());
    assert_eq!(git::repository_status(p).unwrap(), Clean);
}

#[test]
fn nested_directory_and_linked_worktree_resolve_independently() {
    let repo = Repo::new();
    repo.commit("base");
    let linked = repo.0.join("linked tree");
    repo.git(&["worktree", "add", "-b", "topic", "linked tree"]);
    let nested = linked.join("nested");
    fs::create_dir(&nested).unwrap();
    assert_eq!(git::repository_root(&nested).unwrap(), linked);
    assert_eq!(
        git::current_branch(&nested).unwrap().as_deref(),
        Some("topic")
    );
}

#[test]
fn detached_head_retains_commit_and_only_local_branches_are_listed() {
    let repo = Repo::new();
    repo.commit("first");
    repo.commit("second");
    let hash = repo.git(&["rev-parse", "HEAD"]);
    repo.git(&["branch", "feature/docs"]);
    repo.git(&["update-ref", "refs/remotes/origin/other", "HEAD"]);
    repo.git(&["checkout", "--detach"]);
    assert_eq!(git::current_branch(&repo.0).unwrap(), None);
    assert_eq!(git::head_commit(&repo.0).unwrap(), Some(hash));
    assert_eq!(
        git::list_branches(&repo.0).unwrap(),
        ["feature/docs", "main"]
    );
}

#[test]
fn detects_untracked_staged_and_unstaged_without_changing_index() {
    let repo = Repo::new();
    let p = &repo.0;
    fs::write(p.join("note.md"), "new").unwrap();
    assert_eq!(git::repository_status(p).unwrap(), Modified);
    repo.git(&["add", "note.md"]);
    assert_eq!(git::repository_status(p).unwrap(), Modified);
    repo.git(&["commit", "-m", "base"]);
    assert_eq!(git::repository_status(p).unwrap(), Clean);
    fs::write(p.join("note.md"), "changed").unwrap();
    let index = fs::read(p.join(".git/index")).unwrap();
    assert_eq!(git::repository_status(p).unwrap(), Modified);
    assert_eq!(fs::read(p.join(".git/index")).unwrap(), index);
}

#[test]
fn conflict_takes_priority_over_other_changes() {
    let repo = Repo::new();
    repo.commit("base");
    repo.git(&["checkout", "-b", "topic"]);
    repo.commit("topic");
    repo.git(&["checkout", "main"]);
    repo.commit("main");
    let out = Command::new("git")
        .current_dir(&repo.0)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "merge",
            "topic",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    fs::write(repo.0.join("extra"), "untracked").unwrap();
    assert_eq!(git::repository_status(&repo.0).unwrap(), Conflicted);
}

#[test]
fn invalid_paths_are_errors_not_empty_results() {
    let repo = Repo::new();
    let missing = repo.0.join("missing");
    assert!(
        git::repository_root(&missing)
            .unwrap_err()
            .to_string()
            .contains("missing")
    );
    fs::rename(repo.0.join(".git"), repo.0.join("metadata")).unwrap();
    assert!(git::repository_root(&repo.0).is_err());
    assert!(git::repository_status(&repo.0).is_err());
    assert!(git::current_branch(&repo.0).is_err());
    assert!(git::head_commit(&repo.0).is_err());
    assert!(git::list_branches(&repo.0).is_err());
}
