//! Convert a zero-context Git patch into numbered changed lines.

use super::model::Change;
use crate::{
    Result,
    error::{AnalysisError, GitError},
};
use std::path::PathBuf;

fn coordinate(token: Option<&str>) -> Result<usize> {
    token
        .and_then(|s| s.get(1..))
        .and_then(|s| s.split(',').next()?.parse().ok())
        .ok_or(GitError::InvalidOutput("invalid Git hunk header").into())
}

/// Pair patch sections with the ordered NUL-delimited paths, avoiding Git's path quoting.
pub(super) fn changed_lines(files: &[PathBuf], patch: &[u8]) -> Result<Vec<Change>> {
    let mut changes = Vec::new();
    let mut file: usize = 0;
    let (mut old, mut new) = (0, 0);
    let mut hunk = false;
    let text = std::str::from_utf8(patch).map_err(AnalysisError::PatchEncoding)?;
    for line in text.lines() {
        if line.starts_with("diff --git ") {
            file += 1;
            hunk = false;
        } else if let Some(header) = line.strip_prefix("@@ ") {
            let mut fields = header.split_whitespace();
            old = coordinate(fields.next())?;
            new = coordinate(fields.next())?;
            hunk = true;
        } else if hunk {
            let (op, number) = match line.as_bytes().first() {
                Some(b'+') => {
                    new += 1;
                    ('+', new - 1)
                }
                Some(b'-') => {
                    old += 1;
                    ('-', old - 1)
                }
                Some(b' ') => {
                    old += 1;
                    new += 1;
                    continue;
                }
                _ => continue,
            };
            files
                .get(file.saturating_sub(1))
                .ok_or(GitError::InvalidOutput("missing patch path"))?;
            changes.push(Change {
                file,
                op,
                line: number,
                text: line[1..].to_owned(),
            });
        }
    }
    if file != files.len() {
        return Err(GitError::InvalidOutput("Git patch and file list disagree").into());
    }
    Ok(changes)
}
