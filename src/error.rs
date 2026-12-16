//! One error type for the crate, written by hand.
//!
//! Every message is a sentence a person can act on. The house rule is to log *or* return an
//! error, never both, so these are only ever returned and the one place that prints them is
//! `main`.

use std::fmt;
use std::io;

#[derive(Debug)]
pub enum Error {
    /// A file could not be read, created or written. `context` says which and why we wanted it.
    Io { context: String, source: io::Error },
    /// A file was read but is not the JSON we expected.
    Json {
        context: String,
        source: serde_json::Error,
    },
    /// The palette file is unusable.
    Palette(String),
    /// A scripted sitting is malformed.
    Script(String),
    /// The canvas is malformed or does not fit the palette.
    Canvas(String),
    /// A log could not be read back, or replaying it did not reproduce what it recorded.
    Replay(String),
    /// The model provider could not be reached or answered with something unusable.
    Provider(String),
}

impl Error {
    pub fn io(context: impl Into<String>, source: io::Error) -> Self {
        Error::Io {
            context: context.into(),
            source,
        }
    }

    pub fn json(context: impl Into<String>, source: serde_json::Error) -> Self {
        Error::Json {
            context: context.into(),
            source,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io { context, source } => write!(f, "{context}: {source}"),
            Error::Json { context, source } => write!(f, "{context}: {source}"),
            Error::Palette(message) => write!(f, "palette: {message}"),
            Error::Script(message) => write!(f, "script: {message}"),
            Error::Canvas(message) => write!(f, "canvas: {message}"),
            Error::Replay(message) => write!(f, "replay: {message}"),
            Error::Provider(message) => write!(f, "provider: {message}"),
        }
    }
}

// `source` is how a caller walks from "could not read the log" down to the OS error underneath.
impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io { source, .. } => Some(source),
            Error::Json { source, .. } => Some(source),
            _ => None,
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
