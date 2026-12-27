//! The Weft lexer.
//!
//! One file carries several languages, so lexing is modal. Markup content and tags are
//! lexed directly; the body of a raw block (`<props>`, `<actions>`, `<style>`, ...) runs
//! to the first matching close tag outside a string literal and is handed to the script
//! or style lexer; `{...}` interpolations and `<case ...>` patterns are lexed as script;
//! and an element in operand position inside script (`fallback={<Spinner />}`) is lexed
//! as markup again.

use crate::SyntaxError;
use crate::SyntaxKind::{self, *};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Token {
    pub kind: SyntaxKind,
    pub start: usize,
    pub end: usize,
}

/// Tags whose bodies are raw blocks in a sublanguage rather than markup.
pub const RAW_TAGS: &[&str] = &[
    "props",
    "state",
    "derived",
    "events",
    "uses",
    "actions",
    "subscriptions",
    "shortcuts",
    "routes",
    "persist",
    "migrate",
    "script",
    "server",
    "type",
    "meta",
    "theme",
    "style",
    "tests",
];

/// Raw blocks lexed with the style lexer; every other raw block is Weft Script.
const STYLE_TAGS: &[&str] = &["style", "theme"];

pub(crate) fn lex(src: &str) -> Result<Vec<Token>, SyntaxError> {
    let mut lexer = Lexer {
        src,
        pos: 0,
        tokens: Vec::new(),
    };
    lexer.content(false)?;
    Ok(lexer.tokens)
}

/// Lexes a stand-alone Weft Script fragment, such as a message expression in an `on:`
/// attribute.
pub(crate) fn lex_script(src: &str) -> Result<Vec<Token>, SyntaxError> {
    let mut lexer = Lexer {
        src,
        pos: 0,
        tokens: Vec::new(),
    };
    lexer.script(Stop::At(src.len()))?;
    Ok(lexer.tokens)
}

#[derive(Clone, Copy)]
enum Stop {
    /// Stop at a byte offset (the end of a raw block).
    At(usize),
    /// Stop before a `}` at bracket depth zero (the end of an interpolation).
    Brace,
    /// Stop before `>` or `/>` at bracket depth zero (the end of a `<case>` tag).
    TagEnd,
}

struct Lexer<'a> {
    src: &'a str,
    pos: usize,
    tokens: Vec<Token>,
}

fn is_name_start(c: u8) -> bool {
    c.is_ascii_alphabetic()
}

fn is_tag_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'-' || c == b'.'
}

fn is_attr_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_' || c == b'$' || c == b'@'
}

fn is_attr_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b':' | b'.' | b'$' | b'+' | b'@')
}

fn is_ident_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}

fn is_ident_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

fn is_ws(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r')
}

impl<'a> Lexer<'a> {
    fn bytes(&self) -> &'a [u8] {
        self.src.as_bytes()
    }

    fn peek(&self) -> Option<u8> {
        self.bytes().get(self.pos).copied()
    }

    fn peek_at(&self, n: usize) -> Option<u8> {
        self.bytes().get(self.pos + n).copied()
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn err(&self, offset: usize, msg: impl Into<String>) -> SyntaxError {
        SyntaxError::new(self.src, offset, msg)
    }

    fn push(&mut self, kind: SyntaxKind, start: usize) {
        self.tokens.push(Token {
            kind,
            start,
            end: self.pos,
        });
    }

    fn eat_while(&mut self, f: impl Fn(u8) -> bool) {
        while let Some(c) = self.peek() {
            if !f(c) {
                break;
            }
            self.pos += 1;
        }
    }

    fn whitespace(&mut self) -> bool {
        let start = self.pos;
        self.eat_while(is_ws);
        if self.pos > start {
            self.push(WHITESPACE, start);
            true
        } else {
            false
        }
    }

    fn last_significant(&self) -> Option<SyntaxKind> {
        self.tokens
            .iter()
            .rev()
            .map(|t| t.kind)
            .find(|k| !k.is_trivia())
    }

    // ----- Markup -----

    /// Lexes markup content. With `single`, stops after one complete element (used for
    /// element literals inside script).
    fn content(&mut self, single: bool) -> Result<(), SyntaxError> {
        let mut depth = 0usize;
        while self.pos < self.src.len() {
            let rest = self.rest();
            if rest.starts_with("<!--") {
                let start = self.pos;
                match rest.find("-->") {
                    Some(i) => self.pos += i + 3,
                    None => return Err(self.err(start, "unterminated comment")),
                }
                self.push(COMMENT, start);
            } else if rest.starts_with("</") {
                let start = self.pos;
                self.pos += 2;
                self.push(L_ANGLE_SLASH, start);
                self.tag_name(start)?;
                self.whitespace();
                if self.peek() != Some(b'>') {
                    return Err(self.err(self.pos, "expected `>` to end the close tag"));
                }
                let s = self.pos;
                self.pos += 1;
                self.push(R_ANGLE, s);
                if single {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Ok(());
                    }
                }
            } else if rest.starts_with('<') {
                let start = self.pos;
                if !self.peek_at(1).is_some_and(is_name_start) {
                    return Err(self.err(
                        start,
                        "expected a tag name after `<`; write `\\<` for a literal `<`",
                    ));
                }
                let self_closing = self.open_tag()?;
                if !self_closing {
                    depth += 1;
                } else if single && depth == 0 {
                    return Ok(());
                }
            } else if rest.starts_with('{') {
                self.interp()?;
            } else if rest.starts_with('}') {
                return Err(self.err(self.pos, "unexpected `}` in text; write `\\}`"));
            } else {
                self.text()?;
            }
        }
        Ok(())
    }

    fn text(&mut self) -> Result<(), SyntaxError> {
        let start = self.pos;
        while let Some(c) = self.peek() {
            match c {
                b'<' | b'{' | b'}' => break,
                b'\\' => match self.peek_at(1) {
                    Some(b'<' | b'{' | b'}' | b'\\') => self.pos += 2,
                    _ => {
                        return Err(self.err(
                            self.pos,
                            "unknown escape; only `\\<`, `\\{`, `\\}` and `\\\\` are allowed",
                        ));
                    }
                },
                _ => self.pos += 1,
            }
        }
        // Split leading and trailing whitespace off as trivia.
        let slice = &self.src[start..self.pos];
        let lead = slice.len()
            - slice
                .trim_start_matches(|c: char| c.is_ascii_whitespace())
                .len();
        let trail = slice.len()
            - slice
                .trim_end_matches(|c: char| c.is_ascii_whitespace())
                .len();
        let end = self.pos;
        if lead == slice.len() {
            self.tokens.push(Token {
                kind: WHITESPACE,
                start,
                end,
            });
            return Ok(());
        }
        if lead > 0 {
            self.tokens.push(Token {
                kind: WHITESPACE,
                start,
                end: start + lead,
            });
        }
        self.tokens.push(Token {
            kind: TEXT,
            start: start + lead,
            end: end - trail,
        });
        if trail > 0 {
            self.tokens.push(Token {
                kind: WHITESPACE,
                start: end - trail,
                end,
            });
        }
        Ok(())
    }

    fn tag_name(&mut self, tag_start: usize) -> Result<&'a str, SyntaxError> {
        let start = self.pos;
        if !self.peek().is_some_and(is_name_start) {
            return Err(self.err(tag_start, "expected a tag name"));
        }
        self.eat_while(is_tag_char);
        self.push(TAG_NAME, start);
        Ok(&self.src[start..self.pos])
    }

    /// Lexes an open tag and, for a raw tag, its body. Returns whether it self-closed.
    fn open_tag(&mut self) -> Result<bool, SyntaxError> {
        let tag_start = self.pos;
        self.pos += 1;
        self.push(L_ANGLE, tag_start);
        let name = self.tag_name(tag_start)?;
        if name == "case" && self.peek().is_some_and(is_ws) {
            self.whitespace();
            if !matches!(self.peek(), Some(b'>' | b'/')) {
                self.script(Stop::TagEnd)?;
            }
        }
        loop {
            let Some(c) = self.peek() else {
                return Err(self.err(tag_start, format!("unclosed tag `<{name}`")));
            };
            let start = self.pos;
            match c {
                c if is_ws(c) => {
                    self.whitespace();
                }
                b'/' if self.peek_at(1) == Some(b'>') => {
                    self.pos += 2;
                    self.push(SLASH_R_ANGLE, start);
                    return Ok(true);
                }
                b'>' => {
                    self.pos += 1;
                    self.push(R_ANGLE, start);
                    if RAW_TAGS.contains(&name) {
                        self.raw_body(name, tag_start)?;
                    }
                    return Ok(false);
                }
                b'=' => {
                    self.pos += 1;
                    self.push(EQ, start);
                }
                b'"' => {
                    self.pos = self.skip_string(self.pos)?;
                    self.push(STRING, start);
                }
                b'{' => self.interp()?,
                c if is_attr_start(c) => self.attr_name()?,
                _ => {
                    return Err(self.err(start, format!("unexpected `{}` in a tag", c as char)));
                }
            }
        }
    }

    fn attr_name(&mut self) -> Result<(), SyntaxError> {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if is_attr_char(c) {
                self.pos += 1;
            } else if c == b'(' {
                let open = self.pos;
                let mut depth = 0;
                loop {
                    match self.peek() {
                        Some(b'(') => depth += 1,
                        Some(b')') => {
                            depth -= 1;
                            if depth == 0 {
                                self.pos += 1;
                                break;
                            }
                        }
                        Some(_) => {}
                        None => return Err(self.err(open, "unclosed `(` in attribute name")),
                    }
                    self.pos += 1;
                }
            } else {
                break;
            }
        }
        self.push(ATTR_NAME, start);
        Ok(())
    }

    fn interp(&mut self) -> Result<(), SyntaxError> {
        let start = self.pos;
        self.pos += 1;
        self.push(L_BRACE, start);
        self.script(Stop::Brace)?;
        if self.peek() != Some(b'}') {
            return Err(self.err(start, "unclosed `{`"));
        }
        let s = self.pos;
        self.pos += 1;
        self.push(R_BRACE, s);
        Ok(())
    }

    fn raw_body(&mut self, name: &str, tag_start: usize) -> Result<(), SyntaxError> {
        let body_start = self.pos;
        let close = format!("</{name}");
        let mut i = body_start;
        let end = loop {
            let Some(&c) = self.bytes().get(i) else {
                return Err(self.err(tag_start, format!("unclosed `<{name}>`")));
            };
            if c == b'"' || c == b'`' {
                i = self.skip_string(i)?;
                continue;
            }
            if self.src[i..].starts_with(&close) {
                let mut j = i + close.len();
                while self.bytes().get(j).copied().is_some_and(is_ws) {
                    j += 1;
                }
                if self.bytes().get(j) == Some(&b'>') {
                    break i;
                }
            }
            i += 1;
        };
        if STYLE_TAGS.contains(&name) {
            self.style(end)?;
        } else {
            self.script(Stop::At(end))?;
        }
        self.pos = end;
        Ok(())
    }

    /// Skips a string literal starting at `i` (`"` or a backtick), honoring `\` escapes and
    /// `${...}` interpolations. Returns the offset just past the closing quote.
    fn skip_string(&self, i: usize) -> Result<usize, SyntaxError> {
        let bytes = self.bytes();
        let quote = bytes[i];
        let mut j = i + 1;
        loop {
            match bytes.get(j) {
                None => return Err(self.err(i, "unterminated string")),
                Some(b'\\') => j += 2,
                Some(&c) if c == quote => return Ok(j + 1),
                Some(b'$') if bytes.get(j + 1) == Some(&b'{') => {
                    j += 2;
                    let mut depth = 1;
                    while depth > 0 {
                        match bytes.get(j) {
                            None => return Err(self.err(i, "unterminated string")),
                            Some(b'"' | b'`') => {
                                j = self.skip_string(j)?;
                                continue;
                            }
                            Some(b'{') => depth += 1,
                            Some(b'}') => depth -= 1,
                            _ => {}
                        }
                        j += 1;
                    }
                }
                Some(_) => j += 1,
            }
        }
    }

    // ----- Weft Script -----

    fn script(&mut self, stop: Stop) -> Result<(), SyntaxError> {
        let mut depth = 0i32;
        let begin = self.pos;
        loop {
            match stop {
                Stop::At(end) if self.pos >= end => return Ok(()),
                Stop::Brace if depth == 0 && self.peek() == Some(b'}') => return Ok(()),
                Stop::TagEnd
                    if depth == 0
                        && (self.peek() == Some(b'>') || self.rest().starts_with("/>")) =>
                {
                    return Ok(());
                }
                _ => {}
            }
            let limit = match stop {
                Stop::At(end) => end,
                _ => self.src.len(),
            };
            let Some(c) = self.peek() else {
                return Err(self.err(begin, "unexpected end of file in an expression"));
            };
            let start = self.pos;
            match c {
                c if is_ws(c) => {
                    self.whitespace();
                }
                b'/' if self.peek_at(1) == Some(b'/') => {
                    while self.pos < limit && self.peek() != Some(b'\n') {
                        self.pos += 1;
                    }
                    self.push(COMMENT, start);
                }
                b'/' if self.peek_at(1) == Some(b'*') => self.block_comment()?,
                b'"' | b'`' => {
                    self.pos = self.skip_string(self.pos)?;
                    self.push(STRING, start);
                }
                b'0'..=b'9' => self.script_number(),
                b'@' if self.peek_at(1).is_some_and(|c| c.is_ascii_digit()) => {
                    self.pos += 1;
                    self.eat_while(|c| {
                        c.is_ascii_alphanumeric() || matches!(c, b':' | b'-' | b'+' | b'.')
                    });
                    self.push(DATE, start);
                }
                b'@' if self.peek_at(1).is_some_and(is_ident_start) => {
                    self.pos += 1;
                    self.eat_while(is_ident_char);
                    self.push(AT_NAME, start);
                }
                c if is_ident_start(c) => {
                    self.eat_while(is_ident_char);
                    self.push(IDENT, start);
                }
                b'#' if self.peek_at(1) == Some(b'{') => {
                    self.pos += 2;
                    depth += 1;
                    self.push(HASH_BRACE, start);
                }
                b'<' if self.peek_at(1).is_some_and(is_name_start)
                    && matches!(
                        self.last_significant(),
                        Some(
                            L_PAREN
                                | L_BRACK
                                | L_BRACE
                                | HASH_BRACE
                                | COMMA
                                | EQ
                                | FAT_ARROW
                                | COLON
                        )
                    ) =>
                {
                    self.content(true)?;
                }
                b'(' | b'[' | b'{' => {
                    self.pos += 1;
                    depth += 1;
                    self.push(
                        match c {
                            b'(' => L_PAREN,
                            b'[' => L_BRACK,
                            _ => L_BRACE,
                        },
                        start,
                    );
                }
                b')' | b']' | b'}' => {
                    self.pos += 1;
                    depth -= 1;
                    self.push(
                        match c {
                            b')' => R_PAREN,
                            b']' => R_BRACK,
                            _ => R_BRACE,
                        },
                        start,
                    );
                }
                _ => self.script_operator()?,
            }
        }
    }

    fn block_comment(&mut self) -> Result<(), SyntaxError> {
        let start = self.pos;
        match self.rest()[2..].find("*/") {
            Some(i) => self.pos += 2 + i + 2,
            None => return Err(self.err(start, "unterminated comment")),
        }
        self.push(COMMENT, start);
        Ok(())
    }

    fn script_number(&mut self) {
        let start = self.pos;
        self.eat_while(|c| c.is_ascii_digit() || c == b'_');
        if self.peek() == Some(b'.') && self.peek_at(1).is_some_and(|c| c.is_ascii_digit()) {
            self.pos += 1;
            self.eat_while(|c| c.is_ascii_digit() || c == b'_');
        }
        self.eat_while(|c| c.is_ascii_alphabetic());
        self.push(NUMBER, start);
    }

    fn script_operator(&mut self) -> Result<(), SyntaxError> {
        const OPS: &[(&str, SyntaxKind)] = &[
            ("...", DOT3),
            ("++=", CONCAT_EQ),
            ("..", DOT2),
            ("=>", FAT_ARROW),
            ("==", EQ2),
            ("!=", NEQ),
            ("<=", LTE),
            (">=", GTE),
            ("<-", L_ARROW),
            ("->", THIN_ARROW),
            ("|>", PIPE_GT),
            ("||", PIPE2),
            ("&&", AMP2),
            ("+=", PLUS_EQ),
            ("-=", MINUS_EQ),
            ("*=", STAR_EQ),
            ("/=", SLASH_EQ),
            ("=", EQ),
            ("<", LT),
            (">", GT),
            ("+", PLUS),
            ("-", MINUS),
            ("*", STAR),
            ("/", SLASH),
            ("%", PERCENT),
            ("!", BANG),
            ("|", PIPE),
            ("&", AMP),
            (".", DOT),
            (",", COMMA),
            (";", SEMI),
            (":", COLON),
            ("?", QUESTION),
        ];
        let start = self.pos;
        let rest = self.rest();
        for (text, kind) in OPS {
            if rest.starts_with(text) {
                self.pos += text.len();
                self.push(*kind, start);
                return Ok(());
            }
        }
        let ch = rest.chars().next().unwrap_or(' ');
        Err(self.err(start, format!("unexpected `{ch}`")))
    }

    // ----- Styles -----

    fn style(&mut self, end: usize) -> Result<(), SyntaxError> {
        while self.pos < end {
            let c = self.bytes()[self.pos];
            let start = self.pos;
            match c {
                c if is_ws(c) => {
                    self.whitespace();
                }
                b'/' if self.peek_at(1) == Some(b'*') => self.block_comment()?,
                b'"' => {
                    self.pos = self.skip_string(self.pos)?;
                    self.push(STRING, start);
                }
                b'@' if self.peek_at(1).is_some_and(is_ident_start) => {
                    self.pos += 1;
                    self.eat_while(|c| is_ident_char(c) || c == b'-');
                    self.push(AT_KEYWORD, start);
                }
                b'$' if self.peek_at(1).is_some_and(is_ident_start) => {
                    self.pos += 1;
                    self.eat_while(|c| is_ident_char(c) || c == b'-' || c == b'.');
                    self.push(TOKEN_REF, start);
                }
                b'#' if self
                    .peek_at(1)
                    .is_some_and(|c| is_ident_char(c) || c == b'-') =>
                {
                    self.pos += 1;
                    self.eat_while(|c| is_ident_char(c) || c == b'-');
                    self.push(HASH, start);
                }
                b'0'..=b'9' => {
                    self.eat_while(|c| c.is_ascii_digit());
                    if self.peek() == Some(b'.')
                        && self.peek_at(1).is_some_and(|c| c.is_ascii_digit())
                    {
                        self.pos += 1;
                        self.eat_while(|c| c.is_ascii_digit());
                    }
                    if self.peek() == Some(b'%') {
                        self.pos += 1;
                    } else {
                        self.eat_while(|c| c.is_ascii_alphabetic());
                    }
                    self.push(NUMBER, start);
                }
                b'-' if self.peek_at(1).is_some_and(is_ident_start) => {
                    self.pos += 1;
                    self.eat_while(|c| is_ident_char(c) || c == b'-');
                    self.push(IDENT, start);
                }
                c if is_ident_start(c) => {
                    self.eat_while(|c| is_ident_char(c) || c == b'-');
                    self.push(IDENT, start);
                }
                b':' if self.peek_at(1) == Some(b':') => {
                    self.pos += 2;
                    self.push(COLON2, start);
                }
                _ => {
                    let kind = match c {
                        b'{' => L_BRACE,
                        b'}' => R_BRACE,
                        b'(' => L_PAREN,
                        b')' => R_PAREN,
                        b'[' => L_BRACK,
                        b']' => R_BRACK,
                        b':' => COLON,
                        b';' => SEMI,
                        b',' => COMMA,
                        b'.' => DOT,
                        b'>' => GT,
                        b'<' => LT,
                        b'+' => PLUS,
                        b'-' => MINUS,
                        b'~' => TILDE,
                        b'*' => STAR,
                        b'/' => SLASH,
                        b'&' => AMP,
                        b'=' => EQ,
                        b'|' => PIPE,
                        b'^' => CARET,
                        b'%' => PERCENT,
                        b'!' => {
                            return Err(self.err(
                                start,
                                "`!` is not allowed in styles; Weft has no `!important`",
                            ));
                        }
                        _ => {
                            let ch = self.rest().chars().next().unwrap_or(' ');
                            return Err(self.err(start, format!("unexpected `{ch}` in a style")));
                        }
                    };
                    self.pos += 1;
                    self.push(kind, start);
                }
            }
        }
        Ok(())
    }
}
