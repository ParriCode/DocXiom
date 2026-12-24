//! Shared Git process handling.
use crate::{
    Diagnose, DocXiomError, Result,
    error::{GitDetail, GitError, Operation},
};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};
/// Disable optional index writes and avoid inheriting another worktree from a hook.
pub(super) fn invoke(path: &Path, args: &[&str]) -> Result<Output> {
    let operation = args
        .first()
        .ok_or(GitError::InvalidInput("missing Git operation"))?;
    let dir = fs::canonicalize(path).map_err(|e| {
        Operation::Directory(path.file_name().unwrap_or(path.as_os_str()).to_owned()).failed(e)
    })?;
    if !dir
        .metadata()
        .map_err(|e| Operation::Directory(dir.clone().into_os_string()).failed(e))?
        .is_dir()
    {
        return Err(Operation::Directory(dir.into_os_string())
            .failed(std::io::ErrorKind::NotADirectory.into()));
    }
    let mut git = Command::new("git");
    // Ctrl+C reaches the terminal's whole group and could cut a commit in half.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut git, 0);
    git.env("LC_ALL", "C")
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
        .map_err(|e| Operation::Git(operation.to_string()).failed(e))
}

/// Never echo arbitrary Git stderr, which can include paths, file data or credentials.
pub(super) fn git_failure(path: &Path, operation: &str, out: &Output) -> DocXiomError {
    let label = path.file_name().unwrap_or(path.as_os_str());
    let detail = match std::str::from_utf8(&out.stderr) {
        Ok(text) if text.contains("Permission denied") => GitDetail::Permission,
        Ok(text) if text.contains("not a git repository") => GitDetail::NotRepository,
        Ok(text)
            if text.contains("already checked out")
                || text.contains("already used by worktree") =>
        {
            GitDetail::CheckedOut
        }
        Ok(text) if text.contains("Needed a single revision") => GitDetail::Revision,
        Ok(text) if text.trim().is_empty() => GitDetail::Empty,
        Err(_) => GitDetail::Encoding,
        _ => GitDetail::Other,
    };
    GitError::Command {
        reason: detail
            .reason()
            .unwrap_or("The repository could not complete the requested operation.".into()),
        solution: detail
            .solution()
            .unwrap_or("Check the repository state and your access permissions.".into()),
        operation: crate::error::label(operation).unwrap_or("command").into(),
        repository: label.into(),
        status: out.status,
        detail,
    }
    .into()
}

pub(super) fn execute_git(path: &Path, args: &[&str]) -> Result<Vec<u8>> {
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

pub(super) fn git_text(path: &Path, args: &[&str]) -> Result<String> {
    let mut bytes = execute_git(path, args)?;
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
    }
    Ok(String::from_utf8(bytes).map_err(|e| GitError::Encoding {
        operation: args.first().copied().unwrap_or("command").into(),
        source: e.utf8_error(),
    })?)
}
