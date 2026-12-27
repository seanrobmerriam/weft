//! Style parsing, selector matching, the five-layer cascade and computed styles.
//!
//! [`module_styles`] reads and type-checks every style block and theme in a module. A
//! [`Cascade`] matches those sheets against a [`Tree`] of elements, each stamped with
//! the scope of the template that created it, and [`Styles::compute`] resolves an
//! element's style under the inline constraint its parent passes down, which is what
//! container queries read. There is no specificity: a later layer wins, and inside a
//! layer the later rule wins.

mod cascade;
mod props;
mod selector;
mod sheet;
mod tree;
mod value;

pub use cascade::{
    Align, Axis, Cascade, Computed, Display, Distribute, ENGINE_DEFAULTS, Edges, Gap, Length,
    LineHeight, Overflow, Place, Prefs, ROOT_FONT_SIZE, Size, Styles, TextAlign, TextWrap, Track,
};
pub use props::GridLine;
pub use sheet::{Sheet, Theme};
pub use tree::{Element, Node, NodeId, NodeKind, ScopeId, Tree};
pub use value::{Color, Shape};

use weft_syntax::SyntaxKind::*;
use weft_syntax::{SyntaxElement, SyntaxError, SyntaxNode};

/// Every style block and theme in a module, checked.
#[derive(Debug, Clone, Default)]
pub struct ModuleStyles {
    /// Each component's style block, by component name.
    pub components: Vec<(String, Sheet)>,
    /// The document's own style block, if it has one.
    pub document: Option<Sheet>,
    pub themes: Vec<Theme>,
}

impl ModuleStyles {
    pub fn sheet(&self, component: &str) -> Option<&Sheet> {
        self.components
            .iter()
            .find(|(n, _)| n == component)
            .map(|(_, s)| s)
    }
}

fn tag(el: &SyntaxNode) -> String {
    el.children_with_tokens()
        .filter_map(SyntaxElement::into_token)
        .find(|t| t.kind() == TAG_NAME)
        .map(|t| t.text().to_string())
        .unwrap_or_default()
}

fn attr(el: &SyntaxNode, name: &str) -> Option<String> {
    el.children().filter(|n| n.kind() == ATTR).find_map(|a| {
        let toks: Vec<_> = a
            .children_with_tokens()
            .filter_map(SyntaxElement::into_token)
            .filter(|t| !t.kind().is_trivia())
            .collect();
        (toks.first().map(|t| t.text()) == Some(name))
            .then(|| toks.iter().find(|t| t.kind() == STRING))
            .flatten()
            .map(|t| t.text().trim_matches('"').to_string())
    })
}

/// Reads and type-checks every style block and theme in a module, including the tokens
/// each declaration uses.
pub fn module_styles(src: &str) -> Result<ModuleStyles, SyntaxError> {
    let parse = weft_syntax::parse(src)?;
    let reader = sheet::Reader { src };
    let mut out = ModuleStyles::default();
    for el in parse.syntax().descendants().filter(|n| n.kind() == ELEMENT) {
        match tag(&el).as_str() {
            "style" => {
                let Some(node) = el.children().find(|n| n.kind() == STYLE_SHEET) else {
                    continue;
                };
                let sheet = reader.sheet(&node)?;
                let owner = el.ancestors().skip(1).find(|a| {
                    a.kind() == ELEMENT && matches!(tag(a).as_str(), "component" | "document")
                });
                match owner {
                    Some(o) if tag(&o) == "component" => {
                        out.components
                            .push((attr(&o, "name").unwrap_or_default(), sheet));
                    }
                    _ => out.document = Some(sheet),
                }
            }
            "theme" => {
                if let Some(node) = el.children().find(|n| n.kind() == THEME_LIST) {
                    let name = attr(&el, "name").unwrap_or_default();
                    out.themes.push(reader.theme(name, &node)?);
                }
            }
            _ => {}
        }
    }
    // Token shapes: the themes', then every redefinition's.
    let mut known = props::TokenShapes::new();
    for theme in &out.themes {
        for (name, value) in &theme.tokens {
            if let Some(s) = sheet::token_shape(value, &known) {
                known.insert(name.clone(), s);
            }
        }
    }
    let sheets: Vec<&Sheet> = out
        .components
        .iter()
        .map(|(_, s)| s)
        .chain(out.document.iter())
        .collect();
    for s in &sheets {
        for rule in &s.rules {
            for d in &rule.decls {
                if let sheet::Target::Token(name) = &d.target
                    && let Some(shape) = sheet::token_shape(&d.value, &known)
                {
                    known.insert(name.clone(), shape);
                }
            }
        }
    }
    sheet::check_tokens(src, &sheets, &known)?;
    Ok(out)
}
