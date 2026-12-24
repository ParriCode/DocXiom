//! Exercise writes only in disposable repositories.
use docxiom::git::{self, MergeResult::*};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Fixture(PathBuf);
fn git(p: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(p)
        .args([
            "-c",
            "user.name=User",
            "-c",
            "user.email=user@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?} {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().into()
}
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "docxiom writes {}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let f = Self(root.canonicalize().unwrap());
        git(&f.0, &["init", "-b", "main", "user"]);
        let p = f.user();
        fs::write(p.join("note.md"), "base").unwrap();
        git(&p, &["add", "."]);
        git(&p, &["commit", "-m", "base"]);
        f
    }
    fn user(&self) -> PathBuf {
        self.0.join("user")
    }
    fn agent(&self) -> (PathBuf, String) {
        let p = self.user();
        let base = git::create_branch(&p, "integrate", "HEAD").unwrap();
        git::create_branch(&p, "docs-update", "integrate").unwrap();
        let w = git::create_worktree(&p, &self.0.join("agent workspace"), "docs-update").unwrap();
        (w, base)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn edit(w: &Path) -> String {
    fs::write(w.join("note.md"), "candidate").unwrap();
    git::commit_changes(w, &["note.md".into()], "docs: edit note")
        .unwrap()
        .unwrap()
}

#[test]
fn creates_existing_branch_worktree_without_touching_user_edits() {
    let f = Fixture::new();
    let p = f.user();
    fs::write(p.join("note.md"), "pending").unwrap();
    let (w, base) = f.agent();
    assert_eq!(git(&p, &["branch", "--show-current"]), "main");
    assert_eq!(git(&w, &["branch", "--show-current"]), "docs-update");
    assert_eq!(git(&w, &["rev-parse", "HEAD"]), base);
    assert_eq!(fs::read_to_string(p.join("note.md")).unwrap(), "pending");
    assert_eq!(
        git::create_branch(&p, "integrate", "main")
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::AlreadyExists
    );
    assert!(git::create_branch(&p, "bad name", "HEAD").is_err());
    assert!(git::create_worktree(&p, &w, "main").is_err());
    assert!(git::create_worktree(&p, &f.0.join("unknown"), "missing").is_err());
}

#[test]
fn commits_only_literal_authorized_files_and_skips_empty_changes() {
    let f = Fixture::new();
    let (w, _) = f.agent();
    assert_eq!(
        git::commit_changes(&w, &["note.md".into()], "unchanged").unwrap(),
        None
    );
    fs::write(w.join("a[1].md"), "new").unwrap();
    fs::write(w.join("a1.md"), "private").unwrap();
    fs::remove_file(w.join("note.md")).unwrap();
    let id = git::commit_changes(&w, &["a[1].md".into(), "note.md".into()], "docs: replace")
        .unwrap()
        .unwrap();
    assert_eq!(git(&w, &["rev-parse", "HEAD"]), id);
    assert_eq!(git(&w, &["ls-tree", "--name-only", "HEAD"]), "a[1].md");
    assert_eq!(git(&w, &["log", "-1", "--format=%an"]), "DocXiom");
}

#[test]
fn refuses_user_worktree_traversal_directories_and_unrelated_index() {
    let f = Fixture::new();
    let (w, base) = f.agent();
    assert!(git::commit_changes(&f.user(), &["note.md".into()], "bad").is_err());
    for name in ["../user/note.md", ".", ".git", ""] {
        assert!(git::commit_changes(&w, &[name.into()], "bad").is_err());
    }
    fs::write(w.join("other.md"), "pending").unwrap();
    git(&w, &["add", "other.md"]);
    fs::write(w.join("note.md"), "changed").unwrap();
    assert!(git::commit_changes(&w, &["note.md".into()], "bad").is_err());
    assert_eq!(git(&w, &["diff", "--cached", "--name-only"]), "other.md");
    assert_eq!(git(&w, &["rev-parse", "HEAD"]), base);
}

#[test]
fn publishes_exact_candidate_once_and_rejects_stale_or_dirty_state() {
    let f = Fixture::new();
    let (w, base) = f.agent();
    let id = edit(&w);
    assert_eq!(
        git::merge_into_integrate(&w, &id, &id).unwrap(),
        RevisionChanged
    );
    fs::write(w.join("extra"), "pending").unwrap();
    assert!(git::merge_into_integrate(&w, &id, &base).is_err());
    fs::remove_file(w.join("extra")).unwrap();
    assert_eq!(
        git::merge_into_integrate(&w, &id, &base).unwrap(),
        Merged { commit: id.clone() }
    );
    assert_eq!(
        git::merge_into_integrate(&w, &id, &id).unwrap(),
        AlreadyIntegrated
    );
    assert_eq!(git(&w, &["rev-parse", "integrate"]), id);
    assert_eq!(git(&f.user(), &["rev-parse", "HEAD"]), base);
}

#[test]
fn checked_out_integration_branch_is_never_advanced() {
    let f = Fixture::new();
    let (w, base) = f.agent();
    let id = edit(&w);
    git(&f.user(), &["checkout", "integrate"]);
    assert!(git::merge_into_integrate(&w, &id, &base).is_err());
    assert_eq!(git(&f.user(), &["rev-parse", "HEAD"]), base);
    assert_eq!(
        git::repository_status(&f.user()).unwrap(),
        git::RepositoryStatus::Clean
    );
}

#[test]
fn fix_branch_accepts_staged_deletion() {
    let f = Fixture::new();
    git::create_branch(&f.user(), "fix/remove", "HEAD").unwrap();
    let w = git::create_worktree(&f.user(), &f.0.join("fix"), "fix/remove").unwrap();
    git(&w, &["rm", "note.md"]);
    assert!(
        git::commit_changes(&w, &["note.md".into()], "docs: remove")
            .unwrap()
            .is_some()
    );
    assert_eq!(git(&w, &["ls-tree", "--name-only", "HEAD"]), "");
}

#[test]
fn divergent_history_requires_review_without_moving_integrate() {
    for conflict in [true, false] {
        let f = Fixture::new();
        let (w, _) = f.agent();
        let id = edit(&w);
        let p = f.user();
        fs::write(
            p.join(if conflict { "note.md" } else { "other.md" }),
            "independent",
        )
        .unwrap();
        git(&p, &["add", "."]);
        git(&p, &["commit", "-m", "independent"]);
        let tip = git(&p, &["rev-parse", "HEAD"]);
        git(&p, &["branch", "-f", "integrate", "HEAD"]);
        let result = git::merge_into_integrate(&w, &id, &tip).unwrap();
        if conflict {
            assert_eq!(
                result,
                Conflict {
                    files: vec!["note.md".into()]
                }
            );
        } else {
            assert_eq!(result, NeedsValidation);
        }
        assert_eq!(git(&w, &["rev-parse", "integrate"]), tip);
        assert_eq!(git(&w, &["rev-parse", "HEAD"]), id);
    }
}

#[cfg(unix)]
#[test]
fn inaccessible_parent_is_not_a_deleted_or_invalid_file() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    let (w, _) = f.agent();
    let folder = w.join("locked");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("note.md"), "test").unwrap();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o000)).unwrap();
    let probe = folder.join("note.md").symlink_metadata();
    let result = git::commit_changes(&w, &["locked/note.md".into()], "docs: update");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
    if probe.is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied) {
        assert_eq!(
            result.unwrap_err().kind(),
            std::io::ErrorKind::PermissionDenied
        );
    }
}

#[test]
fn missing_worktree_branch_reports_operation_even_with_quiet_git() {
    let f = Fixture::new();
    let dest = f.0.join("agent");
    let error = git::create_worktree(&f.user(), &dest, "missing").unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    assert!(error.to_string().contains("branch"));
    assert!(!dest.exists());
}

#[cfg(unix)]
#[test]
fn registration_failure_reports_the_existing_checkout() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let f = Fixture::new();
    // Git accepts this repository path, but its absolute metadata path
    // cannot be decoded by the text query used to locate the agent marker.
    let repo = f.0.join(OsStr::from_bytes(b"repo-\xff"));
    fs::rename(f.user(), &repo).unwrap();
    git::create_branch(&repo, "docs-update", "HEAD").unwrap();
    let dest = f.0.join("agent");
    let err = git::create_worktree(&repo, &dest, "docs-update").unwrap_err();
    assert!(dest.join(".git").is_file(), "{err}");
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    assert!(err.to_string().contains("worktree created"), "{err}");
    let report = docxiom::Diagnose::diagnose(&err);
    assert!(report.solution.unwrap().contains("git worktree list"));
    assert_eq!(git(&dest, &["branch", "--show-current"]), "docs-update");
}
