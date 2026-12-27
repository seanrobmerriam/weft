//! Selectors: parsing, nesting and matching. There is no specificity; source order and
//! the cascade layer decide.

use weft_syntax::SyntaxKind::*;
use weft_syntax::SyntaxToken;

use crate::tree::{NodeId, ScopeId, Tree};
use crate::value::start;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Combinator {
    Descendant,
    Child,
    Next,
    Later,
}

/// A compound selector: everything that applies to one element.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Compound {
    /// An element or component name; `None` matches any element.
    pub tag: Option<String>,
    /// Starts with `&`; replaced by the enclosing rule's selector.
    pub nest: bool,
    pub host: bool,
    pub simples: Vec<Simple>,
    /// `X::part(name)`: the subject is the part inside the matched host.
    pub part: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Simple {
    Class(String),
    Id(String),
    Attr(String, Option<String>),
    State(String),
    First,
    Last,
    Nth(i32, i32),
    Not(Vec<Selector>),
    Is(Vec<Selector>),
    Has(Vec<Selector>),
}

/// Compounds joined by combinators, left to right. The first combinator only matters
/// in `:has()`, where it relates the compound to the element being tested.
#[derive(Debug, Clone, PartialEq)]
pub struct Selector {
    pub parts: Vec<(Combinator, Compound)>,
}

pub const STATES: &[&str] = &[
    "hover",
    "focus",
    "focus-visible",
    "active",
    "pressed",
    "checked",
    "open",
    "invalid",
    "disabled",
    "entering",
    "leaving",
    "selected",
    "current",
];

#[derive(Debug)]
pub struct SelError {
    pub offset: usize,
    pub message: String,
}

fn err<T>(offset: usize, message: impl Into<String>) -> Result<T, SelError> {
    Err(SelError {
        offset,
        message: message.into(),
    })
}

/// Parses a selector list from the tokens of a `SELECTOR` node (trivia included).
pub fn parse_list(tokens: &[SyntaxToken], end: usize) -> Result<Vec<Selector>, SelError> {
    let mut p = P {
        toks: tokens.to_vec(),
        pos: 0,
        end,
    };
    let list = p.list(false, false)?;
    p.ws();
    if let Some(t) = p.peek() {
        return err(
            start(t),
            format!("unexpected `{}` in the selector", t.text()),
        );
    }
    Ok(list)
}

struct P {
    toks: Vec<SyntaxToken>,
    pos: usize,
    end: usize,
}

impl P {
    fn peek(&self) -> Option<&SyntaxToken> {
        self.toks.get(self.pos)
    }

    fn kind(&self) -> Option<weft_syntax::SyntaxKind> {
        self.peek().map(|t| t.kind())
    }

    fn at_ws(&self) -> bool {
        self.peek().is_some_and(|t| t.kind().is_trivia())
    }

    fn ws(&mut self) -> bool {
        let mut any = false;
        while self.at_ws() {
            self.pos += 1;
            any = true;
        }
        any
    }

    fn offset(&self) -> usize {
        self.peek().map_or(self.end, start)
    }

    fn list(&mut self, inner: bool, relative: bool) -> Result<Vec<Selector>, SelError> {
        let mut out = vec![self.selector(inner, relative)?];
        loop {
            self.ws();
            if self.kind() == Some(COMMA) {
                self.pos += 1;
                out.push(self.selector(inner, relative)?);
            } else {
                return Ok(out);
            }
        }
    }

    fn combinator(&mut self) -> Option<Combinator> {
        let c = match self.kind()? {
            GT => Combinator::Child,
            PLUS => Combinator::Next,
            TILDE => Combinator::Later,
            _ => return None,
        };
        self.pos += 1;
        Some(c)
    }

    fn selector(&mut self, inner: bool, relative: bool) -> Result<Selector, SelError> {
        self.ws();
        let mut parts = Vec::new();
        let mut comb = Combinator::Descendant;
        if relative && let Some(c) = self.combinator() {
            comb = c;
            self.ws();
        }
        loop {
            parts.push((comb, self.compound()?));
            let spaced = self.ws();
            match self.kind() {
                None | Some(COMMA) => break,
                Some(R_PAREN) if inner => break,
                _ => {}
            }
            comb = match self.combinator() {
                Some(c) => {
                    self.ws();
                    c
                }
                None if spaced => Combinator::Descendant,
                None => {
                    let t = self.peek().expect("a token");
                    return err(
                        start(t),
                        format!("unexpected `{}` in the selector", t.text()),
                    );
                }
            };
        }
        Ok(Selector { parts })
    }

    fn ident(&mut self, what: &str) -> Result<String, SelError> {
        match self.peek() {
            Some(t) if t.kind() == IDENT => {
                let s = t.text().to_string();
                self.pos += 1;
                Ok(s)
            }
            _ => err(self.offset(), format!("expected {what}")),
        }
    }

    fn compound(&mut self) -> Result<Compound, SelError> {
        let at = self.offset();
        let mut c = Compound::default();
        let mut star = false;
        match self.kind() {
            Some(AMP) => {
                self.pos += 1;
                c.nest = true;
            }
            Some(STAR) => {
                self.pos += 1;
                star = true;
            }
            Some(IDENT) => {
                let mut name = self.ident("a name")?;
                // `Ui.Card`: a qualified component name.
                while name.starts_with(|ch: char| ch.is_ascii_uppercase())
                    && self.kind() == Some(DOT)
                    && self.toks.get(self.pos + 1).is_some_and(|t| {
                        t.kind() == IDENT
                            && t.text().starts_with(|ch: char| ch.is_ascii_uppercase())
                    })
                {
                    self.pos += 1;
                    name = format!("{name}.{}", self.ident("a name")?);
                }
                c.tag = Some(name);
            }
            _ => {}
        }
        loop {
            match self.kind() {
                Some(DOT) => {
                    self.pos += 1;
                    c.simples
                        .push(Simple::Class(self.ident("a class name after `.`")?));
                }
                Some(HASH) => {
                    let t = self.peek().expect("a token");
                    c.simples.push(Simple::Id(t.text()[1..].to_string()));
                    self.pos += 1;
                }
                Some(L_BRACK) => {
                    self.pos += 1;
                    self.ws();
                    let name = self.ident("an attribute name")?;
                    self.ws();
                    let value = if self.kind() == Some(EQ) {
                        self.pos += 1;
                        self.ws();
                        let v = match self.peek() {
                            Some(t) if matches!(t.kind(), STRING | IDENT | NUMBER) => {
                                let s = t.text().trim_matches('"').to_string();
                                self.pos += 1;
                                s
                            }
                            _ => return err(self.offset(), "expected an attribute value"),
                        };
                        self.ws();
                        Some(v)
                    } else {
                        None
                    };
                    if self.kind() != Some(R_BRACK) {
                        return err(self.offset(), "expected `]`");
                    }
                    self.pos += 1;
                    c.simples.push(Simple::Attr(name, value));
                }
                Some(COLON2) => {
                    self.pos += 1;
                    let at = self.offset();
                    let name = self.ident("a pseudo-element after `::`")?;
                    if name != "part" {
                        return err(
                            at,
                            format!(
                                "unknown pseudo-element `::{name}`; the only one is `::part(name)`"
                            ),
                        );
                    }
                    self.open()?;
                    c.part = Some(self.ident("a part name")?);
                    self.close()?;
                }
                Some(COLON) => {
                    self.pos += 1;
                    let at = self.offset();
                    let name = self.ident("a state after `:`")?;
                    let simple = match name.as_str() {
                        "host" => {
                            c.host = true;
                            continue;
                        }
                        "first" => Simple::First,
                        "last" => Simple::Last,
                        "nth" => {
                            self.open()?;
                            let (a, b) = self.an_b()?;
                            self.close()?;
                            Simple::Nth(a, b)
                        }
                        "not" | "is" | "has" => {
                            self.open()?;
                            let list = self.list(true, name == "has")?;
                            self.ws();
                            self.close()?;
                            match name.as_str() {
                                "not" => Simple::Not(list),
                                "is" => Simple::Is(list),
                                _ => Simple::Has(list),
                            }
                        }
                        s if STATES.contains(&s) => Simple::State(name),
                        _ => return err(at, format!("unknown state `:{name}`")),
                    };
                    c.simples.push(simple);
                }
                _ => break,
            }
        }
        if c == Compound::default() && !star {
            return err(at, "expected a selector");
        }
        Ok(c)
    }

    fn open(&mut self) -> Result<(), SelError> {
        if self.kind() != Some(L_PAREN) {
            return err(self.offset(), "expected `(`");
        }
        self.pos += 1;
        self.ws();
        Ok(())
    }

    fn close(&mut self) -> Result<(), SelError> {
        self.ws();
        if self.kind() != Some(R_PAREN) {
            return err(self.offset(), "expected `)`");
        }
        self.pos += 1;
        Ok(())
    }

    /// `odd`, `even`, `3`, `2n+1`, `-n+3`.
    fn an_b(&mut self) -> Result<(i32, i32), SelError> {
        let at = self.offset();
        let mut text = String::new();
        while let Some(t) = self.peek() {
            if t.kind() == R_PAREN {
                break;
            }
            if !t.kind().is_trivia() {
                text.push_str(t.text());
            }
            self.pos += 1;
        }
        let bad = || SelError {
            offset: at,
            message: format!("`:nth()` takes `An+B`, like `2n+1`, `odd` or `3`; found `{text}`"),
        };
        match text.as_str() {
            "odd" => return Ok((2, 1)),
            "even" => return Ok((2, 0)),
            _ => {}
        }
        match text.split_once('n') {
            None => text.parse().map(|b| (0, b)).map_err(|_| bad()),
            Some((a, b)) => {
                let a = match a {
                    "" | "+" => 1,
                    "-" => -1,
                    _ => a.parse().map_err(|_| bad())?,
                };
                let b = if b.is_empty() {
                    0
                } else {
                    b.trim_start_matches('+').parse().map_err(|_| bad())?
                };
                Ok((a, b))
            }
        }
    }
}

/// Combines a nested rule's selectors with the enclosing rule's.
pub fn nest(
    parents: &[Selector],
    children: &[Selector],
    offset: usize,
) -> Result<Vec<Selector>, SelError> {
    let mut out = Vec::new();
    for p in parents {
        for c in children {
            if c.parts.iter().skip(1).any(|(_, comp)| comp.nest) {
                return err(offset, "`&` goes at the start of a nested selector");
            }
            let mut parts = p.parts.clone();
            let (_, first) = &c.parts[0];
            if first.nest {
                let (comb, mut last) = parts.pop().expect("a compound");
                if last.part.is_some() && (first.tag.is_some() || !first.simples.is_empty()) {
                    return err(offset, "can't add to a `::part()` selector with `&`");
                }
                last.host |= first.host;
                last.simples.extend(first.simples.iter().cloned());
                if first.part.is_some() {
                    last.part = first.part.clone();
                }
                parts.push((comb, last));
            } else {
                parts.push((Combinator::Descendant, first.clone()));
            }
            parts.extend(c.parts[1..].iter().cloned());
            out.push(Selector { parts });
        }
    }
    Ok(out)
}

/// What a match found: whether the subject was reached through `::part()`.
pub struct Matched {
    pub via_part: bool,
}

/// Matching context: the tree, and the scope whose rules are matching (`None` for the
/// engine defaults, which reach every scope).
pub struct Matcher<'t> {
    pub tree: &'t Tree,
    pub scope: Option<ScopeId>,
}

impl Matcher<'_> {
    pub fn matches(&self, sel: &Selector, node: NodeId) -> Option<Matched> {
        let n = sel.parts.len();
        let (_, last) = &sel.parts[n - 1];
        if last.part.is_some() {
            // The subject is a part element; the compound matches its host.
            let el = self.tree.element_data(node)?;
            let name = el.attrs.iter().find(|(k, _)| k == "part").map(|(_, v)| v)?;
            if Some(name) != last.part.as_ref() {
                return None;
            }
            let host = self.tree.host(el.scope)?;
            let mut parts = sel.parts.clone();
            parts[n - 1].1.part = None;
            return self
                .from(&parts, n - 1, host, None)
                .then_some(Matched { via_part: true });
        }
        self.from(&sel.parts, n - 1, node, None)
            .then_some(Matched { via_part: false })
    }

    /// Whether `parts[idx]` matches `node` and everything left of it matches too.
    /// `anchor` is the element a relative selector in `:has()` hangs from.
    fn from(
        &self,
        parts: &[(Combinator, Compound)],
        idx: usize,
        node: NodeId,
        anchor: Option<NodeId>,
    ) -> bool {
        let (comb, compound) = &parts[idx];
        if !self.compound(compound, node) {
            return false;
        }
        if idx == 0 {
            return anchor.is_none_or(|a| self.related(*comb, node, a));
        }
        let try_at = |cand: NodeId| self.from(parts, idx - 1, cand, anchor);
        match comb {
            Combinator::Child => self.tree.parent(node).is_some_and(try_at),
            Combinator::Descendant => {
                let mut cur = self.tree.parent(node);
                while let Some(p) = cur {
                    if try_at(p) {
                        return true;
                    }
                    cur = self.tree.parent(p);
                }
                false
            }
            Combinator::Next => self.prev_sibling(node).is_some_and(try_at),
            Combinator::Later => {
                let sibs = self.tree.element_siblings(node);
                let i = sibs.iter().position(|&s| s == node).unwrap_or(0);
                sibs[..i].iter().rev().any(|&s| try_at(s))
            }
        }
    }

    /// Whether `a` relates to `node` by `comb`, with `a` on the left.
    fn related(&self, comb: Combinator, node: NodeId, a: NodeId) -> bool {
        match comb {
            Combinator::Child => self.tree.parent(node) == Some(a),
            Combinator::Descendant => {
                let mut cur = self.tree.parent(node);
                while let Some(p) = cur {
                    if p == a {
                        return true;
                    }
                    cur = self.tree.parent(p);
                }
                false
            }
            Combinator::Next => self.prev_sibling(node) == Some(a),
            Combinator::Later => {
                let sibs = self.tree.element_siblings(node);
                let i = sibs.iter().position(|&s| s == node).unwrap_or(0);
                sibs[..i].contains(&a)
            }
        }
    }

    fn prev_sibling(&self, node: NodeId) -> Option<NodeId> {
        let sibs = self.tree.element_siblings(node);
        let i = sibs.iter().position(|&s| s == node)?;
        i.checked_sub(1).map(|j| sibs[j])
    }

    fn compound(&self, c: &Compound, node: NodeId) -> bool {
        let Some(el) = self.tree.element_data(node) else {
            return false;
        };
        if c.host {
            // `:host` is this scope's own box, which its parent's template created.
            match self.scope {
                Some(s) if self.tree.host(s) == Some(node) => {}
                _ => return false,
            }
        } else if let Some(s) = self.scope
            && el.scope != s
        {
            return false;
        }
        if let Some(tag) = &c.tag
            && &el.tag != tag
        {
            return false;
        }
        c.simples.iter().all(|s| self.simple(s, node))
    }

    fn simple(&self, s: &Simple, node: NodeId) -> bool {
        let el = self.tree.element_data(node).expect("an element");
        match s {
            Simple::Class(c) => el.classes.iter().any(|x| x == c),
            Simple::Id(i) => el.id.as_deref() == Some(i),
            Simple::Attr(name, value) => el
                .attrs
                .iter()
                .any(|(k, v)| k == name && value.as_ref().is_none_or(|want| want == v)),
            Simple::State(st) => el.states.iter().any(|x| x == st),
            Simple::First => self.tree.element_siblings(node).first() == Some(&node),
            Simple::Last => self.tree.element_siblings(node).last() == Some(&node),
            Simple::Nth(a, b) => {
                let sibs = self.tree.element_siblings(node);
                let i = sibs.iter().position(|&x| x == node).unwrap_or(0) as i32 + 1;
                if *a == 0 {
                    i == *b
                } else {
                    (i - b) % a == 0 && (i - b) / a >= 0
                }
            }
            Simple::Not(list) => !list.iter().any(|sel| self.matches(sel, node).is_some()),
            Simple::Is(list) => list.iter().any(|sel| self.matches(sel, node).is_some()),
            Simple::Has(list) => list.iter().any(|sel| self.has(sel, node)),
        }
    }

    /// `:has(sel)`: some element related to `anchor` matches the relative selector.
    fn has(&self, sel: &Selector, anchor: NodeId) -> bool {
        let candidates: Vec<NodeId> = match sel.parts[0].0 {
            Combinator::Next | Combinator::Later => {
                let mut v = Vec::new();
                if let Some(p) = self.tree.parent(anchor) {
                    for &c in self.tree.children(p) {
                        v.push(c);
                        v.extend(self.descendants(c));
                    }
                }
                v
            }
            _ => self.descendants(anchor),
        };
        let last = sel.parts.len() - 1;
        candidates
            .into_iter()
            .any(|cand| self.from(&sel.parts, last, cand, Some(anchor)))
    }

    fn descendants(&self, node: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut stack: Vec<NodeId> = self.tree.children(node).iter().rev().copied().collect();
        while let Some(n) = stack.pop() {
            out.push(n);
            stack.extend(self.tree.children(n).iter().rev().copied());
        }
        out
    }
}
