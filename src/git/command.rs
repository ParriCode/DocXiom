//! Shared Git process handling.
use std::{
    fs, io,
    path::Path,
    process::{Command, Output},
};
/// Disable optional index writes and avoid inheriting another worktree from a hook.
pub(super) fn invoke(path: &Path, args: &[&str]) -> io::Result<Output> {
    let dir = fs::canonicalize(path).map_err(|e| {
        io::Error::new(
            e.kind(),
            format!("cannot resolve '{}': {e}", path.display()),
        )
    })?;
    Command::new("git")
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
        .map_err(|e| {
            io::Error::new(
                e.kind(),
                format!("cannot launch Git for '{}': {e}", path.display()),
            )
        })
}

pub(super) fn execute_git(path: &Path, args: &[&str]) -> io::Result<Vec<u8>> {
    let out = invoke(path, args)?;
    if !out.status.success() {
        return Err(io::Error::other(format!(
            "git {} failed in '{}' ({}): {}",
            args[0],
            path.display(),
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(out.stdout)
}

pub(super) fn git_text(path: &Path, args: &[&str]) -> io::Result<String> {
    let mut bytes = execute_git(path, args)?;
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
    }
    String::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}
