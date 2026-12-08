//! `ToolError`: what failed, what to do next, and the exit code.
//! See `spec/tool.md`, "Exit codes".

use std::fmt;
use std::path::Path;

/// Exit code of an error.
pub const EXIT_ERROR: u8 = 1;
/// Exit code of wrong arguments (clap's).
pub const EXIT_USAGE: u8 = 2;
/// Exit code of `diff` and `status` with changes, and of `doctor` with a
/// `fail` left.
pub const EXIT_FOUND: u8 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolError {
    pub message: String,
    /// What the user can do about it.
    pub hint: Option<String>,
    pub code: u8,
}

pub type Result<T, E = ToolError> = std::result::Result<T, E>;

impl ToolError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            hint: None,
            code: EXIT_ERROR,
        }
    }

    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// An error reading or writing `path`.
    pub fn io(what: &str, path: &Path, e: &std::io::Error) -> Self {
        Self::new(format!("cannot {what} {}: {e}", path.display()))
    }
}

impl fmt::Display for ToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)?;
        if let Some(h) = &self.hint {
            write!(f, "\n  {h}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ToolError {}

impl From<String> for ToolError {
    fn from(message: String) -> Self {
        Self::new(message)
    }
}

impl From<&str> for ToolError {
    fn from(message: &str) -> Self {
        Self::new(message)
    }
}
