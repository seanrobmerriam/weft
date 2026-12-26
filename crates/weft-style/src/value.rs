//! Style values: parsing the tokens of a declaration, and evaluating lengths.

use weft_syntax::SyntaxKind::*;
use weft_syntax::SyntaxToken;

/// A unit on a number.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Unit {
    None,
    Px,
    Rem,
    Em,
    Ch,
    Lh,
    Percent,
    Fr,
    Cqi,
    Cqb,
    Ms,
    S,
    Deg,
}

impl Unit {
    fn parse(s: &str) -> Option<Unit> {
        Some(match s {
            "" => Unit::None,
            "px" => Unit::Px,
            "rem" => Unit::Rem,
            "em" => Unit::Em,
            "ch" => Unit::Ch,
            "lh" => Unit::Lh,
            "%" => Unit::Percent,
            "fr" => Unit::Fr,
            "cqi" => Unit::Cqi,
            "cqb" => Unit::Cqb,
            "ms" => Unit::Ms,
            "s" => Unit::S,
            "deg" => Unit::Deg,
            _ => return None,
        })
    }

    pub fn is_length(self) -> bool {
        matches!(
            self,
            Unit::Px | Unit::Rem | Unit::Em | Unit::Ch | Unit::Lh | Unit::Cqi | Unit::Cqb
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
}

/// A parsed value term.
#[derive(Debug, Clone, PartialEq)]
pub enum Val {
    Num(f64, Unit),
    Ident(String),
    Str(String),
    /// A hex color, without the `#`.
    Hex(String),
    Token(String),
    /// A function call; each argument is a space-separated list.
    Func(String, Vec<Vec<Val>>),
    /// `name: value` inside a function's arguments.
    Named(String, Vec<Val>),
    Bin(Box<Val>, Op, Box<Val>),
    Neg(Box<Val>),
}

/// A declaration value: comma-separated groups of space-separated terms.
pub type Groups = Vec<Vec<Val>>;

/// A parse failure at a byte offset.
#[derive(Debug, Clone)]
pub struct ValueError {
    pub offset: usize,
    pub message: String,
}

fn err<T>(offset: usize, message: impl Into<String>) -> Result<T, ValueError> {
    Err(ValueError {
        offset,
        message: message.into(),
    })
}

/// Splits a number token's text into its value and unit.
pub fn number(tok: &SyntaxToken) -> Result<(f64, Unit), ValueError> {
    let text = tok.text();
    let split = text
        .char_indices()
        .find(|&(i, c)| {
            !(c.is_ascii_digit()
                || c == '.'
                || c == '_'
                || ((c == 'e' || c == 'E')
                    && text[i + 1..].starts_with(|d: char| d.is_ascii_digit())))
        })
        .map_or(text.len(), |(i, _)| i);
    let (num, unit) = text.split_at(split);
    let value: f64 = num.replace('_', "").parse().map_err(|_| ValueError {
        offset: start(tok),
        message: format!("`{text}` is not a number"),
    })?;
    match Unit::parse(unit) {
        Some(u) => Ok((value, u)),
        None => err(start(tok), format!("unknown unit `{unit}`")),
    }
}

pub(crate) fn start(tok: &SyntaxToken) -> usize {
    usize::from(tok.text_range().start())
}

/// Parses declaration tokens (trivia included, so spaces can separate terms).
pub fn parse_groups(tokens: &[SyntaxToken], end: usize) -> Result<Groups, ValueError> {
    let mut p = Parser {
        toks: tokens.to_vec(),
        pos: 0,
        end,
    };
    let groups = p.groups(false)?;
    if p.pos < p.toks.len() {
        let t = &p.toks[p.pos];
        return err(start(t), format!("unexpected `{}` in the value", t.text()));
    }
    Ok(groups)
}

struct Parser {
    toks: Vec<SyntaxToken>,
    pos: usize,
    end: usize,
}

impl Parser {
    fn skip_ws(&mut self) -> bool {
        let mut any = false;
        while self.pos < self.toks.len() && self.toks[self.pos].kind().is_trivia() {
            self.pos += 1;
            any = true;
        }
        any
    }

    fn peek(&self) -> Option<&SyntaxToken> {
        self.toks.get(self.pos)
    }

    fn offset(&self) -> usize {
        self.peek().map_or(self.end, start)
    }

    fn groups(&mut self, in_func: bool) -> Result<Groups, ValueError> {
        let mut groups = vec![Vec::new()];
        loop {
            self.skip_ws();
            let Some(t) = self.peek().cloned() else { break };
            match t.kind() {
                R_PAREN if in_func => break,
                COMMA => {
                    self.pos += 1;
                    groups.push(Vec::new());
                }
                BANG => {
                    return err(
                        start(&t),
                        "there is no `!important`: a later rule in the same layer wins, and the reader's settings win over all",
                    );
                }
                _ => {
                    let term = self.sum()?;
                    groups.last_mut().expect("a group").push(term);
                }
            }
        }
        if groups.iter().any(Vec::is_empty) && !(groups.len() == 1 && in_func) {
            return err(self.offset(), "expected a value");
        }
        Ok(groups)
    }

    /// Whether the next significant token is an operator with spaces around it (or none).
    fn binary_op(&mut self, ops: &[(weft_syntax::SyntaxKind, Op)]) -> Option<Op> {
        let save = self.pos;
        let spaced = self.skip_ws();
        if let Some(t) = self.peek() {
            for (k, op) in ops {
                if t.kind() == *k {
                    // `a -b` is two terms; `a - b` and `a-b` subtract.
                    let next_spaced = self
                        .toks
                        .get(self.pos + 1)
                        .is_some_and(|n| n.kind().is_trivia());
                    if *k == MINUS && spaced && !next_spaced {
                        break;
                    }
                    self.pos += 1;
                    return Some(*op);
                }
            }
        }
        self.pos = save;
        None
    }

    fn sum(&mut self) -> Result<Val, ValueError> {
        let mut left = self.product()?;
        while let Some(op) = self.binary_op(&[(PLUS, Op::Add), (MINUS, Op::Sub)]) {
            self.skip_ws();
            let right = self.product()?;
            left = Val::Bin(Box::new(left), op, Box::new(right));
        }
        Ok(left)
    }

    fn product(&mut self) -> Result<Val, ValueError> {
        let mut left = self.unary()?;
        while let Some(op) = self.binary_op(&[(STAR, Op::Mul), (SLASH, Op::Div)]) {
            self.skip_ws();
            let right = self.unary()?;
            left = Val::Bin(Box::new(left), op, Box::new(right));
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Val, ValueError> {
        if self.peek().is_some_and(|t| t.kind() == MINUS) {
            self.pos += 1;
            return Ok(Val::Neg(Box::new(self.term()?)));
        }
        self.term()
    }

    fn term(&mut self) -> Result<Val, ValueError> {
        let Some(t) = self.peek().cloned() else {
            return err(self.end, "expected a value");
        };
        self.pos += 1;
        Ok(match t.kind() {
            NUMBER => {
                let (n, u) = number(&t)?;
                Val::Num(n, u)
            }
            STRING => Val::Str(unquote(t.text())),
            HASH => Val::Hex(t.text()[1..].to_string()),
            TOKEN_REF => Val::Token(t.text()[1..].to_string()),
            L_PAREN => {
                self.skip_ws();
                let v = self.sum()?;
                self.skip_ws();
                self.expect_close()?;
                v
            }
            IDENT => {
                let name = t.text().to_string();
                if self.peek().is_some_and(|n| n.kind() == L_PAREN) {
                    self.pos += 1;
                    let args = self.args()?;
                    Val::Func(name, args)
                } else {
                    Val::Ident(name)
                }
            }
            _ => return err(start(&t), format!("unexpected `{}` in the value", t.text())),
        })
    }

    fn args(&mut self) -> Result<Groups, ValueError> {
        let mut groups: Groups = vec![Vec::new()];
        loop {
            self.skip_ws();
            let Some(t) = self.peek().cloned() else {
                return err(self.end, "expected `)`");
            };
            match t.kind() {
                R_PAREN => {
                    self.pos += 1;
                    break;
                }
                COMMA => {
                    self.pos += 1;
                    groups.push(Vec::new());
                }
                IDENT
                    if self
                        .toks
                        .get(self.pos + 1)
                        .is_some_and(|n| n.kind() == COLON) =>
                {
                    self.pos += 2;
                    let mut inner = Vec::new();
                    loop {
                        self.skip_ws();
                        match self.peek().map(|t| t.kind()) {
                            Some(COMMA | R_PAREN) | None => break,
                            _ => inner.push(self.sum()?),
                        }
                    }
                    groups
                        .last_mut()
                        .expect("a group")
                        .push(Val::Named(t.text().to_string(), inner));
                }
                _ => {
                    let v = self.sum()?;
                    groups.last_mut().expect("a group").push(v);
                }
            }
        }
        if groups.len() == 1 && groups[0].is_empty() {
            groups.clear();
        }
        Ok(groups)
    }

    fn expect_close(&mut self) -> Result<(), ValueError> {
        match self.peek() {
            Some(t) if t.kind() == R_PAREN => {
                self.pos += 1;
                Ok(())
            }
            _ => err(self.offset(), "expected `)`"),
        }
    }
}

pub(crate) fn unquote(s: &str) -> String {
    s.get(1..s.len().saturating_sub(1))
        .unwrap_or("")
        .to_string()
}

/// What a value is, for type checking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Length,
    Percent,
    Number,
    Fr,
    Duration,
    Angle,
    Color,
    Font,
    Other,
}

impl Shape {
    pub fn describe(self) -> &'static str {
        match self {
            Shape::Length => "a length",
            Shape::Percent => "a percentage",
            Shape::Number => "a number",
            Shape::Fr => "a fraction",
            Shape::Duration => "a duration",
            Shape::Angle => "an angle",
            Shape::Color => "a color",
            Shape::Font => "a font",
            Shape::Other => "a keyword",
        }
    }
}

/// A color, as written; `light-dark()` and `color-mix()` stay unresolved until computed.
#[derive(Debug, Clone, PartialEq)]
pub enum Color {
    /// Lightness 0 to 1, chroma, hue in degrees, alpha 0 to 1.
    Oklch(f64, f64, f64, f64),
    /// Channels 0 to 255 and alpha 0 to 1.
    Rgb(f64, f64, f64, f64),
    Current,
    Transparent,
    /// `color-mix(a, b, p%)`: `p` of `b` mixed into `a`.
    Mix(Box<Color>, Box<Color>, f64),
    LightDark(Box<Color>, Box<Color>),
}

impl Color {
    pub const BLACK: Color = Color::Oklch(0.0, 0.0, 0.0, 1.0);
}
