//! Helpers shared by the integration tests.
#![allow(dead_code)]

use weft_syntax::{SyntaxElement, SyntaxKind, SyntaxNode};

/// A whitespace-insensitive rendering of a module, used to check that formatting keeps
/// meaning. Markup text keeps its inner spaces (collapsed), but whitespace at the start
/// and end of an element's content is dropped, as the formatter treats it as layout.
/// Everything else is its significant tokens, one space apart.
pub fn meaning(src: &str) -> String {
    let tree = weft_syntax::parse(src).unwrap().syntax();
    let mut out = String::new();
    node_meaning(&tree, &mut out);
    out
}

fn node_meaning(node: &SyntaxNode, out: &mut String) {
    if node.kind() == SyntaxKind::ELEMENT {
        element_meaning(node, out);
        return;
    }
    for child in node.children_with_tokens() {
        match child {
            SyntaxElement::Node(n) => node_meaning(&n, out),
            SyntaxElement::Token(t) if !t.kind().is_trivia() => {
                out.push_str(t.text());
                out.push(' ');
            }
            SyntaxElement::Token(t) if t.kind() == SyntaxKind::COMMENT => {
                out.push_str(t.text());
                out.push(' ');
            }
            _ => {}
        }
    }
}

fn element_meaning(el: &SyntaxNode, out: &mut String) {
    // Markup content: text and whitespace between children, collapsed and trimmed.
    let mut content = String::new();
    let mut in_content = false;
    for child in el.children_with_tokens() {
        match child {
            SyntaxElement::Token(t) => match t.kind() {
                SyntaxKind::R_ANGLE if !in_content => {
                    out.push_str("> ");
                    in_content = true;
                }
                SyntaxKind::WHITESPACE if in_content => content.push(' '),
                SyntaxKind::TEXT => content.push_str(&collapse(t.text())),
                SyntaxKind::COMMENT => {
                    content.push_str(t.text());
                }
                k if k.is_trivia() => {}
                _ => {
                    out.push_str(t.text());
                    out.push(' ');
                }
            },
            SyntaxElement::Node(n) if in_content && n.kind() != SyntaxKind::CLOSE_TAG => {
                let mut inner = String::new();
                node_meaning(&n, &mut inner);
                content.push('\u{1}');
                content.push_str(&inner);
                content.push('\u{1}');
            }
            SyntaxElement::Node(n) => {
                if n.kind() == SyntaxKind::CLOSE_TAG {
                    out.push_str(
                        &collapse(&content)
                            .trim()
                            .replace(" \u{1}", "\u{1}")
                            .replace("\u{1} ", "\u{1}"),
                    );
                    content.clear();
                }
                node_meaning(&n, out);
            }
        }
    }
}

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
        + if s.ends_with(char::is_whitespace) && !s.trim().is_empty() {
            " "
        } else {
            ""
        }
}

/// Wraps markup in a component template inside a module.
pub fn in_template(markup: &str) -> String {
    format!(
        "<weft version=\"1\">\n<component name=\"T\">\n<template>\n{markup}\n</template>\n</component>\n</weft>\n"
    )
}

/// Wraps blocks in a component inside a module.
pub fn in_component(blocks: &str) -> String {
    format!("<weft version=\"1\">\n<component name=\"T\">\n{blocks}\n</component>\n</weft>\n")
}

/// Every node kind in the tree, in preorder.
pub fn node_kinds(src: &str) -> Vec<SyntaxKind> {
    let tree = weft_syntax::parse(src)
        .unwrap_or_else(|e| panic!("{e}\n{src}"))
        .syntax();
    tree.descendants().map(|n| n.kind()).collect()
}

/// How many nodes of a kind the tree holds.
pub fn count(src: &str, kind: SyntaxKind) -> usize {
    node_kinds(src).into_iter().filter(|k| *k == kind).count()
}

/// The text of the first node of a kind, trimmed.
pub fn first_text(src: &str, kind: SyntaxKind) -> String {
    let tree = weft_syntax::parse(src).unwrap().syntax();
    tree.descendants()
        .find(|n| n.kind() == kind)
        .map(|n| n.text().to_string().trim().to_string())
        .unwrap_or_default()
}
