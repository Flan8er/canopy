//! Reading a command's output into types: the [`Query`] trait, and its error.

use std::fmt;

use crate::command::Command;

/// A command whose output Canopy parses. Its format flags are part of the command's declaration,
/// and its parser lives beside it, so the two can't drift apart.
pub trait Query: Into<Command> {
    type Output;
    fn parse(stdout: &str) -> Result<Self::Output, OutputError>;
}

/// Output that isn't in the shape its parser expects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputError {
    /// What was being read, e.g. "status entry".
    pub what: &'static str,
    /// The text that didn't fit, or what was missing.
    pub detail: String,
}

impl OutputError {
    pub fn new(what: &'static str, detail: impl Into<String>) -> Self {
        Self {
            what,
            detail: detail.into(),
        }
    }
}

impl fmt::Display for OutputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "couldn't read git's {}: {}", self.what, self.detail)
    }
}

impl std::error::Error for OutputError {}

/// Splits on NUL, dropping the empty field after a trailing NUL.
pub(crate) fn nul_fields(text: &str) -> Vec<&str> {
    let mut fields: Vec<&str> = text.split('\0').collect();
    if fields.last() == Some(&"") {
        fields.pop();
    }
    fields
}
