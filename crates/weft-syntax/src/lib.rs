//! Lexers and parsers for Weft markup and every sublanguage, a lossless syntax tree, and
//! the canonical formatter behind `weft fmt`.
//!
//! ```
//! let src = "<weft version=\"1\">\n  <document></document>\n</weft>\n";
//! let parse = weft_syntax::parse(src).unwrap();
//! assert_eq!(parse.syntax().to_string(), src);
//! assert_eq!(weft_syntax::format(src).unwrap(), src);
//! ```

mod error;
mod fmt;
mod kind;
mod lexer;
mod parser;

pub use error::SyntaxError;
pub use fmt::format_tree;
pub use kind::{SyntaxElement, SyntaxKind, SyntaxNode, SyntaxToken, WeftLang};
pub use lexer::RAW_TAGS;

/// A successfully parsed `.weft` module.
#[derive(Debug, Clone)]
pub struct Parse {
    green: rowan::GreenNode,
}

impl Parse {
    /// The root of the lossless syntax tree. Its text is exactly the source.
    pub fn syntax(&self) -> SyntaxNode {
        SyntaxNode::new_root(self.green.clone())
    }
}

/// Parses a `.weft` module. Weft has one parse and no error recovery: the file either
/// parses completely or fails with the first located error.
pub fn parse(src: &str) -> Result<Parse, SyntaxError> {
    let tokens = lexer::lex(src)?;
    let green = parser::parse(src, tokens)?;
    Ok(Parse { green })
}

/// Parses a stand-alone Weft Script expression, such as the message expression in an
/// `on:click="..."` attribute. The tree's root is a `ROOT` node holding the expression.
pub fn parse_expression(src: &str) -> Result<Parse, SyntaxError> {
    let tokens = lexer::lex_script(src)?;
    let green = parser::parse_expression(src, tokens)?;
    Ok(Parse { green })
}

/// Formats a `.weft` module in the one canonical style. Formatting changes only
/// whitespace; every other token is kept as written.
pub fn format(src: &str) -> Result<String, SyntaxError> {
    let parse = parse(src)?;
    Ok(format_tree(&parse.syntax()))
}
