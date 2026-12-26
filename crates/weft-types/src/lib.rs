//! Name resolution, type checking and exhaustiveness for Weft modules.
//!
//! [`check`] turns source into a typed [`hir::Module`], or fails with the first located
//! [`Diagnostic`]. The standard plans incremental queries shared with the language
//! server; this slice checks a whole module at once.

mod check;
pub mod hir;

use std::fmt;

pub use check::check;

/// A located error from parsing or checking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub message: String,
    pub offset: usize,
    pub line: usize,
    pub column: usize,
}

impl Diagnostic {
    pub(crate) fn new(src: &str, offset: usize, message: impl Into<String>) -> Self {
        let offset = offset.min(src.len());
        let before = &src[..offset];
        let line = before.matches('\n').count() + 1;
        let line_start = before.rfind('\n').map_or(0, |i| i + 1);
        Diagnostic {
            message: message.into(),
            offset,
            line,
            column: before[line_start..].chars().count() + 1,
        }
    }
}

impl From<weft_syntax::SyntaxError> for Diagnostic {
    fn from(e: weft_syntax::SyntaxError) -> Self {
        Diagnostic {
            message: e.message,
            offset: e.offset,
            line: e.line,
            column: e.column,
        }
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}", self.line, self.column, self.message)
    }
}

impl std::error::Error for Diagnostic {}
