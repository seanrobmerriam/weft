//! Style sheets and themes, read from the syntax tree and type-checked.

use weft_syntax::SyntaxKind::*;
use weft_syntax::{SyntaxElement, SyntaxError, SyntaxNode, SyntaxToken};

use crate::props::{self, PropDef, TokenShapes};
use crate::selector::{self, Selector};
use crate::value::{Groups, Shape, Val, parse_groups, start};

/// A type-checked style block.
#[derive(Debug, Clone, Default)]
pub struct Sheet {
    pub(crate) rules: Vec<Rule>,
    /// Names of the `@keyframes` the sheet defines.
    pub keyframes: Vec<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct Rule {
    pub selectors: Vec<Selector>,
    /// Every enclosing at-rule's condition; all must hold.
    pub conds: Vec<Cond>,
    pub decls: Vec<Decl>,
}

#[derive(Debug, Clone)]
pub(crate) enum Target {
    Prop(&'static PropDef),
    /// `$name: value` redefines a token for the element's subtree.
    Token(String),
}

#[derive(Debug, Clone)]
pub(crate) struct Decl {
    pub target: Target,
    pub value: Groups,
    /// Where the value starts, for errors found later.
    pub offset: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cmp {
    Lt,
    Gt,
    Lte,
    Gte,
}

#[derive(Debug, Clone)]
pub(crate) enum Cond {
    /// `@container`: every comparison must hold. The feature is `inline-size` (true) or
    /// `block-size` (false).
    Container(Vec<(bool, Cmp, Val)>),
    /// `@prefers (feature: value)`.
    Prefers(String, String),
    /// `@output (print)` or `@output (screen)`.
    Output(String),
}

/// A theme: typed tokens.
#[derive(Debug, Clone)]
pub struct Theme {
    pub name: String,
    pub(crate) tokens: Vec<(String, Groups)>,
}

impl Theme {
    /// The token names the theme defines, in order.
    pub fn token_names(&self) -> impl Iterator<Item = &str> {
        self.tokens.iter().map(|(n, _)| n.as_str())
    }
}

pub(crate) struct Reader<'s> {
    pub src: &'s str,
}

type R<T> = Result<T, SyntaxError>;

fn sig(node: &SyntaxNode) -> Vec<SyntaxToken> {
    node.children_with_tokens()
        .filter_map(SyntaxElement::into_token)
        .filter(|t| !t.kind().is_trivia())
        .collect()
}

/// Every token below a node, trivia included, so spaces can separate terms.
fn all_tokens(node: &SyntaxNode) -> Vec<SyntaxToken> {
    node.descendants_with_tokens()
        .filter_map(SyntaxElement::into_token)
        .collect()
}

fn node_end(node: &SyntaxNode) -> usize {
    usize::from(node.text_range().end())
}

fn node_start(node: &SyntaxNode) -> usize {
    usize::from(node.text_range().start())
}

impl Reader<'_> {
    fn err<T>(&self, offset: usize, msg: impl Into<String>) -> R<T> {
        Err(SyntaxError::new(self.src, offset, msg))
    }

    /// Reads a `STYLE_SHEET` node.
    pub fn sheet(&self, node: &SyntaxNode) -> R<Sheet> {
        let mut sheet = Sheet::default();
        for item in node.children() {
            match item.kind() {
                RULE => self.rule(&item, None, &[], &mut sheet)?,
                AT_RULE => self.at_rule(&item, None, &[], &mut sheet)?,
                DECLARATION => {
                    return self.err(
                        node_start(&item),
                        "a declaration needs a rule around it, like `section { ... }`",
                    );
                }
                _ => {}
            }
        }
        Ok(sheet)
    }

    fn rule(
        &self,
        node: &SyntaxNode,
        parents: Option<&[Selector]>,
        conds: &[Cond],
        sheet: &mut Sheet,
    ) -> R<()> {
        let sel_node = node
            .children()
            .find(|n| n.kind() == SELECTOR)
            .expect("a selector");
        let at = node_start(&sel_node);
        let list = selector::parse_list(&all_tokens(&sel_node), node_end(&sel_node))
            .map_err(|e| SyntaxError::new(self.src, e.offset, e.message))?;
        let selectors = match parents {
            Some(p) => selector::nest(p, &list, at)
                .map_err(|e| SyntaxError::new(self.src, e.offset, e.message))?,
            None => {
                if list.iter().any(|s| s.parts.iter().any(|(_, c)| c.nest)) {
                    return self.err(at, "`&` only means something inside another rule");
                }
                list
            }
        };
        let block = node
            .children()
            .find(|n| n.kind() == STYLE_BLOCK)
            .expect("a block");
        self.block(&block, selectors, conds, sheet)
    }

    fn block(
        &self,
        block: &SyntaxNode,
        selectors: Vec<Selector>,
        conds: &[Cond],
        sheet: &mut Sheet,
    ) -> R<()> {
        let index = sheet.rules.len();
        sheet.rules.push(Rule {
            selectors: selectors.clone(),
            conds: conds.to_vec(),
            decls: Vec::new(),
        });
        for item in block.children() {
            match item.kind() {
                DECLARATION => {
                    let d = self.declaration(&item)?;
                    sheet.rules[index].decls.push(d);
                }
                RULE => self.rule(&item, Some(&selectors), conds, sheet)?,
                AT_RULE => self.at_rule(&item, Some(&selectors), conds, sheet)?,
                _ => {}
            }
        }
        Ok(())
    }

    fn at_rule(
        &self,
        node: &SyntaxNode,
        parents: Option<&[Selector]>,
        conds: &[Cond],
        sheet: &mut Sheet,
    ) -> R<()> {
        let kw = sig(node)
            .into_iter()
            .find(|t| t.kind() == AT_KEYWORD)
            .expect("a keyword");
        let prelude = node
            .children()
            .find(|n| n.kind() == AT_PRELUDE)
            .expect("a prelude");
        let block = node.children().find(|n| n.kind() == STYLE_BLOCK);
        let toks = sig(&prelude);
        let at = start(&kw);
        let Some(block) = block else {
            return self.err(at, format!("`{}` needs a block", kw.text()));
        };
        let cond = match kw.text() {
            "@container" => self.container(&prelude, &toks)?,
            "@prefers" => {
                let (f, v) = self.feature(&prelude, &toks)?;
                const KNOWN: &[(&str, &[&str])] = &[
                    ("motion", &["reduce", "no-preference"]),
                    ("contrast", &["more", "less", "no-preference"]),
                    ("scheme", &["light", "dark"]),
                    ("transparency", &["reduce", "no-preference"]),
                ];
                match KNOWN.iter().find(|(k, _)| *k == f) {
                    None => return self.err(node_start(&prelude), format!("unknown preference `{f}`; `@prefers` reads motion, contrast, scheme and transparency")),
                    Some((_, vals)) if !vals.contains(&v.as_str()) => {
                        return self.err(node_start(&prelude), format!("`{f}` is {}", vals.join(" or ")));
                    }
                    _ => Cond::Prefers(f, v),
                }
            }
            "@output" => {
                let word = match &toks[..] {
                    [l, w, r] if l.kind() == L_PAREN && r.kind() == R_PAREN => w.text().to_string(),
                    [w] if w.kind() == IDENT => w.text().to_string(),
                    _ => return self.err(node_start(&prelude), "expected `(print)` or `(screen)`"),
                };
                if word != "print" && word != "screen" {
                    return self.err(node_start(&prelude), "expected `(print)` or `(screen)`");
                }
                Cond::Output(word)
            }
            "@keyframes" => {
                let name = match &toks[..] {
                    [t] if t.kind() == IDENT => t.text().to_string(),
                    _ => return self.err(node_start(&prelude), "`@keyframes` takes a name"),
                };
                // Steps are `from`, `to` or percentages; their declarations are checked.
                for step in block.children().filter(|n| n.kind() == RULE) {
                    let sel = step
                        .children()
                        .find(|n| n.kind() == SELECTOR)
                        .expect("a selector");
                    for t in sig(&sel) {
                        let ok = match t.kind() {
                            IDENT => t.text() == "from" || t.text() == "to",
                            NUMBER => t.text().ends_with('%'),
                            COMMA => true,
                            _ => false,
                        };
                        if !ok {
                            return self
                                .err(start(&t), "a keyframe step is `from`, `to` or a percentage");
                        }
                    }
                    let b = step
                        .children()
                        .find(|n| n.kind() == STYLE_BLOCK)
                        .expect("a block");
                    for d in b.children().filter(|n| n.kind() == DECLARATION) {
                        self.declaration(&d)?;
                    }
                }
                sheet.keyframes.push(name);
                return Ok(());
            }
            other => {
                return self.err(at, format!("unknown at-rule `{other}`; there are @container, @prefers, @output and @keyframes"));
            }
        };
        let mut conds = conds.to_vec();
        conds.push(cond);
        match parents {
            // Inside a rule, an at-rule's declarations apply to the enclosing selector.
            Some(p) => self.block(&block, p.to_vec(), &conds, sheet),
            None => {
                for item in block.children() {
                    match item.kind() {
                        RULE => self.rule(&item, None, &conds, sheet)?,
                        AT_RULE => self.at_rule(&item, None, &conds, sheet)?,
                        DECLARATION => {
                            return self.err(
                                node_start(&item),
                                "a declaration here needs a rule around it",
                            );
                        }
                        _ => {}
                    }
                }
                Ok(())
            }
        }
    }

    /// `(name: value)`.
    fn feature(&self, prelude: &SyntaxNode, toks: &[SyntaxToken]) -> R<(String, String)> {
        match toks {
            [l, f, c, v, r]
                if l.kind() == L_PAREN
                    && c.kind() == COLON
                    && r.kind() == R_PAREN
                    && f.kind() == IDENT
                    && v.kind() == IDENT =>
            {
                Ok((f.text().to_string(), v.text().to_string()))
            }
            _ => self.err(node_start(prelude), "expected `(feature: value)`"),
        }
    }

    /// `(inline-size > 40rem)`, joined with `and`.
    fn container(&self, prelude: &SyntaxNode, toks: &[SyntaxToken]) -> R<Cond> {
        let bad = || {
            self.err(
                node_start(prelude),
                "expected `(inline-size > 40rem)`, joined with `and`",
            )
        };
        let mut out = Vec::new();
        let mut i = 0;
        loop {
            let Some(l) = toks.get(i) else { return bad() };
            if l.kind() != L_PAREN {
                return bad();
            }
            let (Some(f), Some(op)) = (toks.get(i + 1), toks.get(i + 2)) else {
                return bad();
            };
            let inline = match f.text() {
                "inline-size" => true,
                "block-size" => false,
                "width" | "height" => {
                    return self.err(start(f), format!("there is no `{}`: directions are logical, so use `inline-size` or `block-size`", f.text()));
                }
                _ => return bad(),
            };
            let cmp = match op.kind() {
                LT => Cmp::Lt,
                GT => Cmp::Gt,
                LTE => Cmp::Lte,
                GTE => Cmp::Gte,
                _ => return bad(),
            };
            let Some(close) = toks[i..].iter().position(|t| t.kind() == R_PAREN) else {
                return bad();
            };
            let value_toks = &toks[i + 3..i + close];
            let groups = parse_groups(
                value_toks,
                value_toks
                    .last()
                    .map_or(0, |t| usize::from(t.text_range().end())),
            )
            .map_err(|e| SyntaxError::new(self.src, e.offset, e.message))?;
            let v = match &groups[..] {
                [g] if g.len() == 1 => g[0].clone(),
                _ => return bad(),
            };
            match props::shape(&v, None) {
                Ok(Some(Shape::Length) | None) => {}
                _ => {
                    return self.err(
                        start(&value_toks[0]),
                        "a container query compares with a length",
                    );
                }
            }
            out.push((inline, cmp, v));
            i += close + 1;
            match toks.get(i) {
                None => break,
                Some(t) if t.kind() == IDENT && t.text() == "and" => i += 1,
                Some(_) => return bad(),
            }
        }
        Ok(Cond::Container(out))
    }

    fn declaration(&self, node: &SyntaxNode) -> R<Decl> {
        let prop = node
            .children()
            .find(|n| n.kind() == PROPERTY)
            .expect("a property");
        let name_tok = sig(&prop).into_iter().next().expect("a name");
        let value = node
            .children()
            .find(|n| n.kind() == STYLE_VALUE)
            .expect("a value");
        let offset = node_start(&value);
        let groups = parse_groups(&all_tokens(&value), node_end(&value))
            .map_err(|e| SyntaxError::new(self.src, e.offset, e.message))?;
        let target = if name_tok.kind() == TOKEN_REF {
            Target::Token(name_tok.text()[1..].to_string())
        } else {
            let Some(def) = props::lookup(name_tok.text()) else {
                return self.err(start(&name_tok), props::unknown(name_tok.text()));
            };
            props::check(def, &groups, None).map_err(|m| SyntaxError::new(self.src, offset, m))?;
            Target::Prop(def)
        };
        Ok(Decl {
            target,
            value: groups,
            offset,
        })
    }

    /// Reads a `THEME_LIST` node.
    pub fn theme(&self, name: String, node: &SyntaxNode) -> R<Theme> {
        let mut tokens = Vec::new();
        for entry in node.children().filter(|n| n.kind() == THEME_ENTRY) {
            let path = entry
                .children()
                .find(|n| n.kind() == TOKEN_PATH)
                .expect("a path");
            let key: String = sig(&path).iter().map(|t| t.text()).collect();
            let value = entry
                .children()
                .find(|n| n.kind() == STYLE_VALUE)
                .expect("a value");
            let groups = parse_groups(&all_tokens(&value), node_end(&value))
                .map_err(|e| SyntaxError::new(self.src, e.offset, e.message))?;
            tokens.push((key, groups));
        }
        Ok(Theme { name, tokens })
    }
}

/// The shape of a token's value: the shape of its first term.
pub(crate) fn token_shape(groups: &Groups, known: &TokenShapes) -> Option<Shape> {
    let first = groups.first()?.first()?;
    props::shape(first, Some(known)).ok().flatten()
}

/// Checks every declaration's tokens: each must exist and fit the property's type.
pub(crate) fn check_tokens(
    src: &str,
    sheets: &[&Sheet],
    known: &TokenShapes,
) -> Result<(), SyntaxError> {
    for sheet in sheets {
        for rule in &sheet.rules {
            for d in &rule.decls {
                match &d.target {
                    Target::Prop(def) => props::check(def, &d.value, Some(known))
                        .map_err(|m| SyntaxError::new(src, d.offset, m))?,
                    Target::Token(_) => {
                        for v in d.value.iter().flatten() {
                            props::shape(v, Some(known))
                                .map_err(|m| SyntaxError::new(src, d.offset, m))?;
                        }
                    }
                }
            }
        }
    }
    Ok(())
}
