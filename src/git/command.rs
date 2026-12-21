//! Shared Git process handling.
use crate::failure::with_context;
use std::{
    fs, io,
    path::Path,
    process::{Command, Output},
};
/// Disable optional index writes and avoid inheriting another worktree from a hook.
pub(super) fn invoke(path: &Path, args: &[&str]) -> io::Result<Output> {
    let operation = args
        .first()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing Git operation"))?;
    let dir = fs::canonicalize(path).map_err(|e| {
        with_context(
            e,
            format!(
                "cannot resolve {:?} for git {operation}",
                path.file_name().unwrap_or(path.as_os_str())
            ),
        )
    })?;
    Command::new("git")
        .env("LC_ALL", "C")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .env("GIT_AUTHOR_NAME", "DocXiom")
        .env("GIT_AUTHOR_EMAIL", "docxiom@localhost")
        .env("GIT_COMMITTER_NAME", "DocXiom")
        .env("GIT_COMMITTER_EMAIL", "docxiom@localhost")
        .args([
            "--literal-pathspecs",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "commit.gpgSign=false",
        ])
        .arg("--no-optional-locks")
        .arg("-C")
        .arg(&dir)
        .args(args)
        .output()
        .map_err(|e| with_context(e, format!("cannot launch git {operation}")))
}

/// Never echo arbitrary Git stderr, which can include paths, file data or credentials.
pub(super) fn git_failure(path: &Path, operation: &str, out: &Output) -> io::Error {
    let label = path.file_name().unwrap_or(path.as_os_str());
    let detail = match std::str::from_utf8(&out.stderr) {
        Ok(text) if text.contains("Permission denied") => "permission denied",
        Ok(text) if text.contains("not a git repository") => "not a Git repository",
        Ok(text)
            if text.contains("already checked out")
                || text.contains("already used by worktree") =>
        {
            "branch already checked out"
        }
        Ok(text) if text.contains("Needed a single revision") => "revision could not be resolved",
        Ok(text) if text.trim().is_empty() => "no diagnostic from Git",
        Err(_) => "non-UTF-8 Git diagnostic",
        _ => "check repository state and permissions",
    };
    io::Error::other(format!(
        "git {operation} failed in {label:?} ({}): {detail}",
        out.status
    ))
}

pub(super) fn execute_git(path: &Path, args: &[&str]) -> io::Result<Vec<u8>> {
    let out = invoke(path, args)?;
    if !out.status.success() {
        return Err(git_failure(
            path,
            args.first().copied().unwrap_or("command"),
            &out,
        ));
    }
    Ok(out.stdout)
}

pub(super) fn git_text(path: &Path, args: &[&str]) -> io::Result<String> {
    let mut bytes = execute_git(path, args)?;
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
    }
    String::from_utf8(bytes).map_err(|e| {
        let operation = args.first().copied().unwrap_or("command");
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "git {operation} returned invalid UTF-8 at byte {}",
                e.utf8_error().valid_up_to()
            ),
        )
    })
}
