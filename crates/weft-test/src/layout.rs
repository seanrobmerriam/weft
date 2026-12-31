//! Layout-tree and pixel snapshots of whole modules: check, mount, view, style, lay
//! out and paint.

use weft_layout::{LayoutBox, layout};
use weft_runtime::{Attr, Runtime, View};
use weft_script::{Env, Machine, Value, compile};
use weft_style::{Cascade, ModuleStyles, NodeId, ScopeId, Tree, module_styles};
use weft_syntax::SyntaxKind::*;
use weft_syntax::{SyntaxElement, SyntaxNode};

use crate::TestHost;

/// Lays out a module at `width` pixels and returns its layout tree as text.
///
/// `target` names the component to mount with its default props. Without one, the
/// module's document is laid out, or its only component.
pub fn layout_module(src: &str, target: Option<&str>, width: f32) -> Result<String, String> {
    let (tree, boxes) = layout_tree(src, target, width)?;
    Ok(boxes.snapshot(&tree))
}

/// Renders a module like [`layout_module`] lays it out, and returns a PNG file.
pub fn render_module(src: &str, target: Option<&str>, width: f32) -> Result<Vec<u8>, String> {
    let (_, boxes) = layout_tree(src, target, width)?;
    Ok(weft_render::encode_png(&weft_render::render(&boxes)))
}

fn layout_tree(src: &str, target: Option<&str>, width: f32) -> Result<(Tree, LayoutBox), String> {
    let module = weft_types::check(src).map_err(|e| e.to_string())?;
    let styles = module_styles(src).map_err(|e| e.to_string())?;
    let parse = weft_syntax::parse(src).map_err(|e| e.to_string())?;
    let document = parse
        .syntax()
        .descendants()
        .find(|n| n.kind() == ELEMENT && tag(n) == "document");
    let names: Vec<&str> = module.components.iter().map(|c| c.name.as_str()).collect();
    let index = match target {
        Some(name) => Some(
            names
                .iter()
                .position(|n| *n == name)
                .ok_or_else(|| format!("no component named `{name}`"))?,
        ),
        None if document.is_some() => None,
        None => match names.len() {
            0 => return Err("nothing to lay out: the module has no document or component".into()),
            1 => Some(0),
            _ => {
                return Err(format!(
                    "the module has several components; name one with --component: {}",
                    names.join(", ")
                ));
            }
        },
    };
    let mut tree = Tree::new();
    let (root, scope) = match index {
        Some(i) => {
            let program = compile(&module);
            let comp = &module.components[i];
            let compiled = &program.components[i];
            let mut props = Vec::new();
            for (p, default) in comp.props.iter().zip(&compiled.prop_defaults) {
                let Some(chunk) = default else {
                    return Err(format!(
                        "the prop `{}` has no default, so `{}` can't be laid out on its own yet",
                        p.name, comp.name
                    ));
                };
                let mut env = Env::new(Value::record(vec![]), Value::record(vec![]));
                props.push(
                    Machine::new(&program)
                        .run(chunk, &mut env, vec![])
                        .map_err(|t| format!("the default of `{}` trapped with {t}", p.name))?,
                );
            }
            let mut rt = Runtime::new(&program, TestHost::default());
            let id = rt
                .mount(i, Value::record(props))
                .map_err(|t| format!("a state initializer trapped with {t}"))?;
            let view = rt.view(id).map_err(|e| e.to_string())?;
            let host = tree.element(None, &comp.name, ScopeId::DOCUMENT);
            let scope = tree.new_scope(host);
            for v in &view {
                add_view(&mut tree, host, scope, v)?;
            }
            (host, Some((comp.name.clone(), scope)))
        }
        None => {
            let doc = document.expect("a document");
            let body = doc
                .children()
                .find(|n| n.kind() == ELEMENT && tag(n) == "body")
                .ok_or("the document has no `<body>`")?;
            let root = tree.element(None, "body", ScopeId::DOCUMENT);
            add_markup(&mut tree, root, &body)?;
            (root, None)
        }
    };
    let boxes = cascade_and_layout(&tree, &styles, root, scope, width);
    Ok((tree, boxes))
}

fn cascade_and_layout(
    tree: &Tree,
    styles: &ModuleStyles,
    root: NodeId,
    scope: Option<(String, ScopeId)>,
    width: f32,
) -> LayoutBox {
    let mut c = Cascade::new(tree);
    for t in &styles.themes {
        c.theme(t);
    }
    if let Some(doc) = &styles.document {
        c.sheet(ScopeId::DOCUMENT, doc);
    }
    if let Some((name, scope)) = &scope
        && let Some(sheet) = styles.sheet(name)
    {
        c.sheet(*scope, sheet);
    }
    let computed = c.finish();
    layout(tree, &computed, root, width)
}

fn add_view(tree: &mut Tree, parent: NodeId, scope: ScopeId, v: &View) -> Result<(), String> {
    match v {
        View::Text(t) => {
            tree.text(parent, t);
        }
        View::Element {
            tag,
            attrs,
            children,
        } => {
            let id = tree.element(Some(parent), tag, scope);
            for (name, value) in attrs {
                match (name.as_str(), value) {
                    ("class", Attr::Text(t)) => {
                        t.split_whitespace().for_each(|c| tree.add_class(id, c))
                    }
                    ("id", Attr::Text(t)) => tree.set_id(id, t),
                    (n, Attr::Value(Value::Bool(on))) if n.starts_with("class:") => {
                        if *on {
                            tree.add_class(id, &n["class:".len()..]);
                        }
                    }
                    (n, _) if n.starts_with("style:") => {
                        return Err(format!(
                            "`{n}` directives are not supported yet; they arrive with the renderer (build order step 5)"
                        ));
                    }
                    (n, Attr::Text(t)) => tree.set_attr(id, n, t),
                    (n, Attr::Bare) => tree.set_attr(id, n, ""),
                    _ => {}
                }
            }
            for c in children {
                add_view(tree, id, scope, c)?;
            }
        }
    }
    Ok(())
}

fn tag(el: &SyntaxNode) -> String {
    el.children_with_tokens()
        .filter_map(SyntaxElement::into_token)
        .find(|t| t.kind() == TAG_NAME)
        .map(|t| t.text().to_string())
        .unwrap_or_default()
}

/// Static document markup, with the same whitespace rules as rendered templates.
fn add_markup(tree: &mut Tree, parent: NodeId, el: &SyntaxNode) -> Result<(), String> {
    enum Piece {
        Text(String),
        El(SyntaxNode),
    }
    let mut pieces: Vec<Piece> = Vec::new();
    for child in el.children_with_tokens() {
        match child {
            SyntaxElement::Token(t) if matches!(t.kind(), TEXT | WHITESPACE) => {
                match pieces.last_mut() {
                    Some(Piece::Text(s)) => s.push_str(t.text()),
                    _ => pieces.push(Piece::Text(t.text().to_string())),
                }
            }
            SyntaxElement::Node(n) if n.kind() == INTERP => {
                return Err("expressions in a document's body are not supported yet".into());
            }
            SyntaxElement::Node(n) if n.kind() == ELEMENT => pieces.push(Piece::El(n)),
            _ => {}
        }
    }
    let last = pieces.len().saturating_sub(1);
    for (i, p) in pieces.into_iter().enumerate() {
        match p {
            Piece::Text(t) => {
                let mut s = collapse(&t);
                if i == 0 {
                    s = s.trim_start().to_string();
                }
                if i == last {
                    s = s.trim_end().to_string();
                }
                if !s.is_empty() {
                    tree.text(parent, &s);
                }
            }
            Piece::El(n) => {
                let id = tree.element(Some(parent), &tag(&n), ScopeId::DOCUMENT);
                for attr in n.children().filter(|a| a.kind() == ATTR) {
                    let toks: Vec<_> = attr
                        .children_with_tokens()
                        .filter_map(SyntaxElement::into_token)
                        .collect();
                    let name = toks
                        .iter()
                        .find(|t| t.kind() == ATTR_NAME)
                        .map(|t| t.text().to_string())
                        .unwrap_or_default();
                    let value = toks
                        .iter()
                        .find(|t| t.kind() == STRING)
                        .map(|t| t.text().trim_matches('"').to_string());
                    match (name.as_str(), value) {
                        ("class", Some(v)) => {
                            v.split_whitespace().for_each(|c| tree.add_class(id, c))
                        }
                        ("id", Some(v)) => tree.set_id(id, &v),
                        (n, Some(v)) => tree.set_attr(id, n, &v),
                        _ => {}
                    }
                }
                add_markup(tree, id, &n)?;
            }
        }
    }
    Ok(())
}

fn collapse(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars() {
        if c.is_whitespace() {
            space = true;
        } else {
            if space {
                out.push(' ');
                space = false;
            }
            out.push(c);
        }
    }
    if space {
        out.push(' ');
    }
    out
}
