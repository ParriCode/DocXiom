//! Attach context without discarding the original I/O error or its kind.
use std::{error::Error, fmt, io};

#[derive(Debug)]
struct Failure {
    context: String,
    source: io::Error,
    secondary: Option<io::Error>,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.secondary {
            Some(other) => write!(f, "{}. {}: {other}", self.source, self.context),
            None => write!(f, "{}: {}", self.context, self.source),
        }
    }
}

impl Error for Failure {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.source)
    }
}

pub(crate) fn with_context(source: io::Error, context: impl Into<String>) -> io::Error {
    io::Error::new(
        source.kind(),
        Failure {
            context: context.into(),
            source,
            secondary: None,
        },
    )
}

pub(crate) fn with_secondary(
    source: io::Error,
    context: impl Into<String>,
    other: io::Error,
) -> io::Error {
    io::Error::new(
        source.kind(),
        Failure {
            context: context.into(),
            source,
            secondary: Some(other),
        },
    )
}
