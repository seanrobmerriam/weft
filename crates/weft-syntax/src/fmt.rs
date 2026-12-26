//! The canonical formatter behind `weft fmt`.
//!
//! The style has no options. Formatting changes only whitespace:
//!
//! - Markup is indented two spaces per level. An element whose content is only child
//!   elements puts each child on its own line; an element with text or interpolations
//!   is printed on one line, with runs of spaces collapsed and the spaces at the start
//!   and end of its content dropped.
//! - A raw block written on one line stays on one line; otherwise its body is indented
//!   one level inside the tag.
//! - Inside Weft Script and style blocks the author's line breaks are kept (at most one
//!   blank line in a row), indentation follows bracket nesting, and spaces within a line
//!   are normalized. In selectors and style values, where a space can change meaning
//!   (`a .b` versus `a.b`), whether a space was there is kept.
//! - Child elements written on one line stay on one line if they fit in 100 columns.
//! - `<elif />` and `<else />` sit level with their `<if>`.
//! - Open tags longer than 100 columns put one attribute per line.

use crate::SyntaxKind::{self, *};
use crate::{SyntaxElement, SyntaxNode, SyntaxToken};

const WIDTH: usize = 100;
const INDENT: &str = "  ";

/// Formats a parsed module.
pub fn format_tree(root: &SyntaxNode) -> String {
    let mut lines = Vec::new();
    let mut pending_blank = false;
    let mut seen_item = false;
    for child in root.children_with_tokens() {
        match child {
            SyntaxElement::Token(t) if t.kind() == WHITESPACE => {
                if seen_item && newlines(t.text()) >= 2 {
                    pending_blank = true;
                }
            }
            SyntaxElement::Token(t) => {
                push_item(&mut lines, &mut pending_blank, vec![t.text().to_string()]);
                seen_item = true;
            }
            SyntaxElement::Node(n) => {
                push_item(&mut lines, &mut pending_blank, element_lines(&n, 0));
                seen_item = true;
            }
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

fn push_item(lines: &mut Vec<String>, pending_blank: &mut bool, item: Vec<String>) {
    if *pending_blank && !lines.is_empty() {
        lines.push(String::new());
    }
    *pending_blank = false;
    lines.extend(item);
}

fn newlines(s: &str) -> usize {
    s.matches('\n').count()
}

fn pad(indent: usize) -> String {
    INDENT.repeat(indent)
}

// ----- Markup -----

/// The pieces of an element.
struct Parts {
    name: String,
    head: Vec<String>,
    self_closing: bool,
    /// Children between the open tag and the close tag.
    body: Vec<SyntaxElement>,
    raw: bool,
}

fn parts(el: &SyntaxNode) -> Parts {
    let mut name = String::new();
    let mut head = Vec::new();
    let mut self_closing = false;
    let mut body = Vec::new();
    let mut in_body = false;
    for child in el.children_with_tokens() {
        if in_body {
            if child.kind() == CLOSE_TAG {
                break;
            }
            body.push(child);
            continue;
        }
        match child {
            SyntaxElement::Token(t) => match t.kind() {
                TAG_NAME => name = t.text().to_string(),
                R_ANGLE => in_body = true,
                SLASH_R_ANGLE => self_closing = true,
                _ => {}
            },
            SyntaxElement::Node(n) => match n.kind() {
                CASE_PATTERN => {
                    let inner: Vec<_> = n.children_with_tokens().collect();
                    head.push(inline_script(&inner));
                }
                ATTR => head.push(attr_text(&n)),
                _ => {}
            },
        }
    }
    let raw = crate::RAW_TAGS.contains(&name.as_str());
    Parts {
        name,
        head,
        self_closing,
        body,
        raw,
    }
}

fn attr_text(attr: &SyntaxNode) -> String {
    let mut out = String::new();
    for child in attr.children_with_tokens() {
        match child {
            SyntaxElement::Token(t) if t.kind() != WHITESPACE => out.push_str(t.text()),
            SyntaxElement::Node(n) if n.kind() == INTERP => out.push_str(&interp_text(&n)),
            _ => {}
        }
    }
    out
}

fn interp_text(interp: &SyntaxNode) -> String {
    let inner: Vec<SyntaxElement> = interp
        .children_with_tokens()
        .filter(|c| c.as_node().is_some() || !matches!(c.kind(), L_BRACE | R_BRACE))
        .collect();
    format!("{{{}}}", inline_script(&inner))
}

fn open_tag(p: &Parts) -> String {
    let mut s = format!("<{}", p.name);
    for h in &p.head {
        s.push(' ');
        s.push_str(h);
    }
    s.push_str(if p.self_closing { " />" } else { ">" });
    s
}

fn open_tag_lines(p: &Parts, indent: usize) -> Vec<String> {
    let one = format!("{}{}", pad(indent), open_tag(p));
    if one.len() <= WIDTH || p.head.len() < 2 {
        return vec![one];
    }
    let mut lines = vec![format!("{}<{}", pad(indent), p.name)];
    for h in &p.head {
        lines.push(format!("{}{h}", pad(indent + 1)));
    }
    lines.push(format!(
        "{}{}",
        pad(indent),
        if p.self_closing { "/>" } else { ">" }
    ));
    lines
}

enum Content {
    Ws(String),
    Text(String),
    Comment(String),
    Element(SyntaxNode),
    Interp(SyntaxNode),
}

fn content(body: &[SyntaxElement]) -> Vec<Content> {
    body.iter()
        .map(|c| match c {
            SyntaxElement::Token(t) => match t.kind() {
                WHITESPACE => Content::Ws(t.text().to_string()),
                COMMENT => Content::Comment(t.text().to_string()),
                _ => Content::Text(t.text().split_whitespace().collect::<Vec<_>>().join(" ")),
            },
            SyntaxElement::Node(n) if n.kind() == INTERP => Content::Interp(n.clone()),
            SyntaxElement::Node(n) => Content::Element(n.clone()),
        })
        .collect()
}

fn element_lines(el: &SyntaxNode, indent: usize) -> Vec<String> {
    let p = parts(el);
    if p.self_closing {
        return open_tag_lines(&p, indent);
    }
    let close = format!("</{}>", p.name);
    if p.raw {
        return raw_lines(&p, indent, &close);
    }
    let items = content(&p.body);
    let has_inline = items
        .iter()
        .any(|c| matches!(c, Content::Text(_) | Content::Interp(_)));
    let has_children = items
        .iter()
        .any(|c| matches!(c, Content::Element(_) | Content::Comment(_)));
    let mut lines = open_tag_lines(&p, indent);
    if has_inline || !has_children {
        let last = lines.pop().unwrap_or_default();
        lines.push(format!("{last}{}{close}", inline_content(&items)));
        return lines;
    }
    // Children written on one line stay on one line when they fit.
    let source: String = p.body.iter().map(|c| c.to_string()).collect();
    if !source.contains('\n') && lines.len() == 1 {
        let one = format!("{}{}{close}", lines[0], inline_content(&items));
        if one.len() <= WIDTH {
            return vec![one];
        }
    }
    let mut pending_blank = false;
    let mut started = false;
    for item in &items {
        match item {
            Content::Ws(ws) => {
                if started && newlines(ws) >= 2 {
                    pending_blank = true;
                }
            }
            Content::Comment(c) => {
                push_item(
                    &mut lines,
                    &mut pending_blank,
                    vec![format!("{}{c}", pad(indent + 1))],
                );
                started = true;
            }
            Content::Element(n) => {
                // `<elif />` and `<else />` sit level with their `<if>`, like `else` in code.
                let separator = p.name == "if" && matches!(parts(n).name.as_str(), "elif" | "else");
                let child_indent = if separator { indent } else { indent + 1 };
                push_item(
                    &mut lines,
                    &mut pending_blank,
                    element_lines(n, child_indent),
                );
                started = true;
            }
            Content::Text(_) | Content::Interp(_) => {}
        }
    }
    lines.push(format!("{}{close}", pad(indent)));
    lines
}

fn raw_lines(p: &Parts, indent: usize, close: &str) -> Vec<String> {
    let mut lines = open_tag_lines(p, indent);
    let atoms = atoms(&p.body);
    if atoms.is_empty() {
        let last = lines.pop().unwrap_or_default();
        lines.push(format!("{last}{close}"));
        return lines;
    }
    let source: String = p.body.iter().map(|c| c.to_string()).collect();
    if !source.contains('\n') {
        let last = lines.pop().unwrap_or_default();
        lines.push(format!("{last} {} {close}", join_line(&atoms)));
        return lines;
    }
    lines.extend(layout_lines(&atoms, indent + 1));
    lines.push(format!("{}{close}", pad(indent)));
    lines
}

/// Prints content on one line, collapsing whitespace and trimming both ends.
fn inline_content(items: &[Content]) -> String {
    let mut out = String::new();
    let mut space = false;
    for item in items {
        let piece = match item {
            Content::Ws(_) => {
                space = true;
                continue;
            }
            Content::Text(t) => t.clone(),
            Content::Comment(c) => c.clone(),
            Content::Element(n) => inline_element(n),
            Content::Interp(n) => interp_text(n),
        };
        if space && !out.is_empty() {
            out.push(' ');
        }
        space = false;
        out.push_str(&piece);
    }
    out
}

fn inline_element(el: &SyntaxNode) -> String {
    let p = parts(el);
    if p.self_closing {
        return open_tag(&p);
    }
    let close = format!("</{}>", p.name);
    let inner = if p.raw {
        let a = atoms(&p.body);
        if a.is_empty() {
            String::new()
        } else {
            format!(" {} ", join_line(&a))
        }
    } else {
        inline_content(&content(&p.body))
    };
    format!("{}{inner}{close}", open_tag(&p))
}

// ----- Script and style -----

/// A significant token (or an element literal) with what the formatter needs to know.
#[derive(Debug, Clone)]
struct Atom {
    text: String,
    kind: SyntaxKind,
    parent: SyntaxKind,
    /// Whether whitespace or a comment came before it in the source.
    ws_before: bool,
    /// Newlines in the whitespace before it.
    nl_before: usize,
    /// Bracket depth inside the enclosing selector or value, before this token.
    depth: i32,
}

impl Atom {
    fn is_line_comment(&self) -> bool {
        self.kind == COMMENT && self.text.starts_with("//")
    }
}

struct AtomCollector {
    atoms: Vec<Atom>,
    ws: bool,
    nl: usize,
    depth: i32,
}

fn atoms(elements: &[SyntaxElement]) -> Vec<Atom> {
    let mut c = AtomCollector {
        atoms: Vec::new(),
        ws: false,
        nl: 0,
        depth: 0,
    };
    for e in elements {
        c.element(e);
    }
    c.atoms
}

impl AtomCollector {
    fn element(&mut self, e: &SyntaxElement) {
        match e {
            SyntaxElement::Token(t) => self.token(t),
            SyntaxElement::Node(n) if n.kind() == ELEMENT => {
                let parent = n.parent().map_or(ROOT, |p| p.kind());
                self.push(inline_element(n), ELEMENT, parent);
            }
            SyntaxElement::Node(n) => {
                if matches!(n.kind(), SELECTOR | STYLE_VALUE | AT_PRELUDE) {
                    self.depth = 0;
                }
                for child in n.children_with_tokens() {
                    self.element(&child);
                }
            }
        }
    }

    fn token(&mut self, t: &SyntaxToken) {
        if t.kind() == WHITESPACE {
            self.ws = true;
            self.nl += newlines(t.text());
            return;
        }
        let parent = t.parent().map_or(ROOT, |p| p.kind());
        self.push(t.text().to_string(), t.kind(), parent);
        if t.kind() == COMMENT {
            self.ws = true;
        }
    }

    fn push(&mut self, text: String, kind: SyntaxKind, parent: SyntaxKind) {
        if kind.is_close() {
            self.depth -= 1;
        }
        self.atoms.push(Atom {
            text,
            kind,
            parent,
            ws_before: self.ws,
            nl_before: self.nl,
            depth: self.depth,
        });
        if kind.is_open() {
            self.depth += 1;
        }
        self.ws = false;
        self.nl = 0;
    }
}

fn is_style(parent: SyntaxKind) -> bool {
    matches!(
        parent,
        STYLE_SHEET
            | RULE
            | SELECTOR
            | STYLE_BLOCK
            | DECLARATION
            | PROPERTY
            | STYLE_VALUE
            | AT_RULE
            | AT_PRELUDE
            | THEME_LIST
            | THEME_ENTRY
            | TOKEN_PATH
    )
}

/// Whether a space goes between two atoms on the same line.
fn space_between(a: &Atom, b: &Atom) -> bool {
    if a.kind == COMMENT || b.kind == COMMENT {
        return true;
    }
    if is_style(a.parent) || is_style(b.parent) {
        return style_space(a, b);
    }
    script_space(a, b)
}

fn style_space(a: &Atom, b: &Atom) -> bool {
    // Block punctuation.
    if b.kind == L_BRACE || a.kind == L_BRACE || b.kind == R_BRACE {
        return !(a.kind == L_BRACE && b.kind == R_BRACE);
    }
    if a.kind == R_BRACE {
        return true;
    }
    if b.kind == SEMI || b.kind == COMMA {
        return false;
    }
    if a.kind == SEMI || a.kind == COMMA {
        return true;
    }
    if a.parent == TOKEN_PATH && b.parent == TOKEN_PATH {
        return false;
    }
    // `prop: value` and `token.path: value`.
    if b.kind == COLON && matches!(b.parent, DECLARATION | THEME_ENTRY) {
        return false;
    }
    if a.kind == COLON && matches!(a.parent, DECLARATION | THEME_ENTRY) {
        return true;
    }
    if a.kind == L_PAREN || a.kind == L_BRACK || b.kind == R_PAREN || b.kind == R_BRACK {
        return false;
    }
    if a.parent == AT_PRELUDE && b.parent == AT_PRELUDE {
        if b.kind == COLON {
            return false;
        }
        if a.kind == COLON {
            return true;
        }
    }
    if a.parent == SELECTOR && b.parent == SELECTOR {
        let combinator = |x: &Atom| matches!(x.kind, GT | TILDE | PLUS) && x.depth == 0;
        if combinator(a) || combinator(b) {
            return true;
        }
    }
    b.ws_before
}

fn script_space(a: &Atom, b: &Atom) -> bool {
    let generic = |x: &Atom| matches!(x.parent, TYPE_ARGS | TYPE_PARAMS);
    // Inside a key chord (`mod+k`), keep the source spacing.
    if a.parent == CHORD && b.parent == CHORD {
        return b.ws_before;
    }
    // Empty braces.
    if matches!(a.kind, L_BRACE | HASH_BRACE) && b.kind == R_BRACE {
        return false;
    }
    // No space after.
    match a.kind {
        L_PAREN | L_BRACK | DOT | DOT3 | DOT2 => return false,
        MINUS | BANG if matches!(a.parent, PREFIX_EXPR | LITERAL_PAT) => return false,
        LT if generic(a) => return false,
        _ => {}
    }
    // No space before.
    match b.kind {
        R_PAREN | R_BRACK | COMMA | SEMI | DOT | DOT2 | QUESTION | COLON => return false,
        LT | GT if generic(b) => return false,
        L_PAREN
            if matches!(b.parent, ARG_LIST | PARAM_LIST | CTOR_PAT | VARIANT)
                && matches!(a.kind, IDENT | AT_NAME | R_PAREN | R_BRACK | GT | NUMBER) =>
        {
            return false;
        }
        L_BRACK if matches!(b.parent, INDEX_EXPR | ARRAY_TYPE) => return false,
        _ => {}
    }
    true
}

/// Joins atoms on one line.
fn join_line<'a>(atoms: impl IntoIterator<Item = &'a Atom>) -> String {
    let mut out = String::new();
    let mut prev: Option<&Atom> = None;
    for a in atoms {
        if prev.is_some_and(|p| space_between(p, a)) {
            out.push(' ');
        }
        out.push_str(&a.text);
        prev = Some(a);
    }
    out
}

/// Formats an inline script fragment (an interpolation or a `case` pattern). If it holds
/// a line comment, it can't be joined onto one line, so it is kept as written.
fn inline_script(elements: &[SyntaxElement]) -> String {
    let a = atoms(elements);
    if a.iter().any(Atom::is_line_comment) {
        let text: String = elements.iter().map(|e| e.to_string()).collect();
        return text.trim().to_string();
    }
    join_line(&a)
}

fn ends_continued(a: &Atom) -> bool {
    matches!(
        a.kind,
        FAT_ARROW
            | EQ
            | PIPE_GT
            | THIN_ARROW
            | L_ARROW
            | AMP2
            | PIPE2
            | PLUS
            | MINUS
            | STAR
            | SLASH
            | PERCENT
            | EQ2
            | NEQ
            | LTE
            | GTE
            | PIPE
    ) && !is_style(a.parent)
        && a.parent != PREFIX_EXPR
}

fn starts_continued(a: &Atom) -> bool {
    matches!(a.kind, PIPE_GT | DOT | PIPE | AMP2 | PIPE2 | THIN_ARROW) && !is_style(a.parent)
}

/// Lays atoms out over lines, keeping the author's line breaks and indenting by bracket
/// nesting from `base`.
fn layout_lines(atoms: &[Atom], base: usize) -> Vec<String> {
    let mut rows: Vec<(bool, Vec<&Atom>)> = Vec::new();
    for (i, a) in atoms.iter().enumerate() {
        if i == 0 || a.nl_before > 0 {
            rows.push((i > 0 && a.nl_before >= 2, Vec::new()));
        }
        if let Some(row) = rows.last_mut() {
            row.1.push(a);
        }
    }
    let mut lines = Vec::new();
    // Each open bracket remembers the indent of the line that opened it.
    let mut stack: Vec<usize> = Vec::new();
    let mut prev_last: Option<&Atom> = None;
    for (blank, row) in rows {
        let first = row[0];
        let mut indent = if first.kind.is_close() {
            stack.last().copied().unwrap_or(base)
        } else {
            stack.last().map_or(base, |i| i + 1)
        };
        if let Some(prev) = prev_last {
            let continued = (ends_continued(prev) || starts_continued(first))
                && !first.kind.is_close()
                && !prev.kind.is_open();
            if continued {
                indent += 1;
            }
        }
        if blank {
            lines.push(String::new());
        }
        for a in &row {
            if a.kind.is_close() {
                stack.pop();
            }
            if a.kind.is_open() {
                stack.push(indent);
            }
        }
        lines.push(format!("{}{}", pad(indent), join_line(row.iter().copied())));
        prev_last = row.last().copied();
    }
    lines
}
