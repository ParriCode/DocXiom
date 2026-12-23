//! Shared handling of the TOML files that DocXiom owns.

use crate::{
    Result,
    error::{Operation, with_secondary},
};
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

/// Locate a parser failure without copying the input, which can contain secrets.
pub(crate) fn toml_line(error: &toml::de::Error, contents: &str) -> Option<usize> {
    let before = contents.get(..error.span()?.start)?;
    Some(before.bytes().filter(|&b| b == b'\n').count() + 1)
}

/// Replace a TOML file through a flushed sibling `.toml.tmp` file.
/// `operation` binds each failed stage to the caller's diagnostic.
pub(crate) fn replace_file(
    path: &Path,
    contents: &str,
    operation: fn(&'static str, PathBuf) -> Operation,
) -> Result<()> {
    let temporary = path.with_extension("toml.tmp");
    let temp_error = |stage, e| operation(stage, temporary.clone()).failed(e);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|e| temp_error("create temporary file", e))?;
    let result = (|| {
        file.write_all(contents.as_bytes())
            .map_err(|e| temp_error("write temporary file", e))?;
        file.sync_all()
            .map_err(|e| temp_error("flush temporary file to disk", e))?;
        drop(file);
        fs::rename(&temporary, path)
            .map_err(|e| operation("replace file", path.to_owned()).failed(e))
    })();
    result.map_err(|primary| match fs::remove_file(&temporary) {
        Ok(()) => primary,
        Err(e) if e.kind() == io::ErrorKind::NotFound => primary,
        Err(cleanup) => with_secondary(primary, "could not remove temporary file", cleanup),
    })
}
