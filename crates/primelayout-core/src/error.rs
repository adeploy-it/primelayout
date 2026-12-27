//! One error type for the whole pipeline.
//!
//! A template is a file a person edits, so every failure carries the line it
//! happened on. Line `0` means "no line applies" — a missing font file, a
//! data file that is not an object.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    /// 1-based line in the template, or 0 when the problem has no line.
    pub line: usize,
    pub message: String,
}

impl Error {
    pub fn at(line: usize, message: impl Into<String>) -> Self {
        Error {
            line,
            message: message.into(),
        }
    }

    pub fn new(message: impl Into<String>) -> Self {
        Error {
            line: 0,
            message: message.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.line == 0 {
            write!(f, "{}", self.message)
        } else {
            write!(f, "line {}: {}", self.line, self.message)
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;
