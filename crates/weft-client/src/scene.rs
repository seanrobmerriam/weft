//! Loading a module and running it: mounting, frames, hit testing and clicks.

use std::collections::HashMap;

use weft_layout::{LayoutBox, layout};
use weft_render::{Canvas, Rgba, display_list, paint, scale_items};
use weft_runtime::{Attr, Envelope, Handler, Host, InstanceId, Runtime, View};
use weft_script::{Env, Machine, Program, Value, compile};
use weft_style::{Cascade, ModuleStyles, NodeId, ScopeId, Tree, module_styles};
use weft_syntax::SyntaxKind::*;
use weft_syntax::{SyntaxElement, SyntaxNode};
use weft_types::hir::Module;

/// What a module shows: one of its components, or its document.
enum Target {
    Component { index: usize, props: Value },
    Document(SyntaxNode),
}

/// A checked and compiled module, ready to run.
pub struct App {
    module: Module,
    program: Program,
    styles: ModuleStyles,
    target: Target,
}

impl App {
    /// Checks and compiles a module. `target` names the component to mount with its
    /// default props; without one, the module's document is shown, or its only
    /// component.
    pub fn load(src: &str, target: Option<&str>) -> Result<App, String> {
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
                0 => {
                    return Err(
                        "nothing to lay out: the module has no document or component".into(),
                    );
                }
                1 => Some(0),
                _ => {
                    return Err(format!(
                        "the module has several components; name one with --component: {}",
                        names.join(", ")
                    ));
                }
            },
        };
        let program = compile(&module);
        let target = match index {
            Some(i) => {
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
                Target::Component {
                    index: i,
                    props: Value::record(props),
                }
            }
            None => {
                let doc = document.expect("a document");
                let body = doc
                    .children()
                    .find(|n| n.kind() == ELEMENT && tag(n) == "body")
                    .ok_or("the document has no `<body>`")?;
                Target::Document(body)
            }
        };
        Ok(App {
            module,
            program,
            styles,
            target,
        })
    }

    /// The window title: the component's name, or "Weft" for a document.
    pub fn title(&self) -> &str {
        match &self.target {
            Target::Component { index, .. } => &self.module.components[*index].name,
            Target::Document(_) => "Weft",
        }
    }
}

/// A running app: the mounted component, if any, on a host.
pub struct Session<'a, H: Host> {
    app: &'a App,
    mounted: Option<(Runtime<'a, H>, InstanceId)>,
    host: Option<H>,
}

impl<'a, H: Host> Session<'a, H> {
    pub fn new(app: &'a App, host: H) -> Result<Self, String> {
        match &app.target {
            Target::Component { index, props } => {
                let mut rt = Runtime::new(&app.program, host);
                let id = rt
                    .mount(*index, props.clone())
                    .map_err(|t| format!("a state initializer trapped with {t}"))?;
                Ok(Session {
                    app,
                    mounted: Some((rt, id)),
                    host: None,
                })
            }
            Target::Document(_) => Ok(Session {
                app,
                mounted: None,
                host: Some(host),
            }),
        }
    }

    /// The host that runs this session's commands.
    pub fn host_mut(&mut self) -> &mut H {
        match &mut self.mounted {
            Some((rt, _)) => &mut rt.host,
            None => self.host.as_mut().expect("a host"),
        }
    }

    /// Styles and lays out the current view at `width` pixels.
    pub fn frame(&self, width: f32) -> Result<Frame, String> {
        let mut tree = Tree::new();
        let mut handlers = HashMap::new();
        let (root, scope) = match (&self.app.target, &self.mounted) {
            (Target::Component { index, .. }, Some((rt, id))) => {
                let comp = &self.app.module.components[*index];
                let view = rt.view(*id).map_err(|e| e.to_string())?;
                let host = tree.element(None, &comp.name, ScopeId::DOCUMENT);
                let scope = tree.new_scope(host);
                for v in &view {
                    add_view(&mut tree, &mut handlers, host, scope, v)?;
                }
                (host, Some((comp.name.clone(), scope)))
            }
            (Target::Document(body), _) => {
                let root = tree.element(None, "body", ScopeId::DOCUMENT);
                add_markup(&mut tree, root, body)?;
                (root, None)
            }
            _ => unreachable!("a component target is always mounted"),
        };
        let boxes = cascade_and_layout(&tree, &self.app.styles, root, scope, width);
        Ok(Frame {
            tree,
            boxes,
            handlers,
        })
    }

    /// Clicks at `x`, `y` in the frame's coordinates. Runs the `on:click` of the
    /// innermost element there that has one, and every message that follows. Returns
    /// whether anything handled the click.
    pub fn click(&mut self, frame: &Frame, x: f32, y: f32) -> Result<bool, String> {
        let Some(handler) = frame.hit(x, y) else {
            return Ok(false);
        };
        let Some((rt, id)) = &mut self.mounted else {
            return Ok(false);
        };
        let mut env = Env::new(rt.state(*id).clone(), rt.props(*id).clone());
        let mut args = Vec::new();
        for chunk in &handler.args {
            args.push(
                Machine::new(&self.app.program)
                    .run(chunk, &mut env, vec![Value::Unit])
                    .map_err(|t| format!("the click's arguments trapped with {t}"))?,
            );
        }
        rt.dispatch(Envelope {
            instance: *id,
            action: handler.action as u32,
            args,
        });
        self.drain()?;
        Ok(true)
    }

    /// Finishes a command with its result, and runs every message that follows.
    pub fn complete(
        &mut self,
        handle: weft_runtime::CmdHandle,
        result: Value,
    ) -> Result<(), String> {
        if let Some((rt, _)) = &mut self.mounted {
            rt.complete(handle, result);
        }
        self.drain()
    }

    fn drain(&mut self) -> Result<(), String> {
        let Some((rt, _)) = &mut self.mounted else {
            return Ok(());
        };
        let comp = match &self.app.target {
            Target::Component { index, .. } => &self.app.module.components[*index],
            Target::Document(_) => return Ok(()),
        };
        rt.drain().map_err(|f| {
            format!(
                "`{}` trapped with {}, and its changes were rolled back",
                comp.actions[f.action as usize].name, f.trap
            )
        })
    }

    /// A state field of the mounted component, shown as text.
    pub fn state_field(&self, name: &str) -> Option<String> {
        let (rt, id) = self.mounted.as_ref()?;
        let Target::Component { index, .. } = &self.app.target else {
            return None;
        };
        let i = self.app.module.components[*index]
            .state
            .iter()
            .position(|f| f.name == name)?;
        rt.state(*id).field(i as u32).map(|v| v.to_string())
    }
}

/// One styled, laid-out view: what to paint and where clicks land.
pub struct Frame {
    tree: Tree,
    boxes: LayoutBox,
    handlers: HashMap<NodeId, Handler>,
}

impl Frame {
    /// The layout tree as text, as `weft layout` prints it.
    pub fn snapshot(&self) -> String {
        self.boxes.snapshot(&self.tree)
    }

    /// The root layout box.
    pub fn boxes(&self) -> &LayoutBox {
        &self.boxes
    }

    /// Paints the frame on a white canvas `width` by `height` device pixels, with
    /// layout pixels scaled by `scale`. Content past the canvas is clipped.
    pub fn paint(&self, width: usize, height: usize, scale: f32) -> Canvas {
        let mut c = Canvas::new(width.max(1), height.max(1), Rgba::WHITE);
        let mut items = display_list(&self.boxes);
        scale_items(&mut items, scale);
        paint(&mut c, &items);
        c
    }

    /// The click handler for a point: the innermost element there with an `on:click`.
    pub fn hit(&self, x: f32, y: f32) -> Option<&Handler> {
        let mut node = innermost(&self.boxes, x, y)?;
        loop {
            if let Some(h) = self.handlers.get(&node) {
                return Some(h);
            }
            node = self.tree.parent(node)?;
        }
    }

    /// The top-left corner of the first `role` element whose label is `label`: its
    /// `label` attribute, or else its trimmed text.
    pub fn find(&self, role: &str, label: &str) -> Option<(f32, f32)> {
        fn walk<'b>(b: &'b LayoutBox, out: &mut Vec<&'b LayoutBox>) {
            out.push(b);
            for c in &b.children {
                walk(c, out);
            }
        }
        let mut all = Vec::new();
        walk(&self.boxes, &mut all);
        all.into_iter()
            .find(|b| {
                b.node.is_some_and(|n| {
                    self.tree.tag(n) == Some(role) && self.label(n).as_deref() == Some(label)
                })
            })
            .map(|b| (b.x, b.y))
    }

    fn label(&self, n: NodeId) -> Option<String> {
        let el = self.tree.element_data(n)?;
        if let Some((_, l)) = el.attrs.iter().find(|(k, _)| k == "label") {
            return Some(l.clone());
        }
        fn text(t: &Tree, n: NodeId, out: &mut String) {
            if let Some(s) = t.text_of(n) {
                out.push_str(s);
            }
            for c in t.children(n) {
                text(t, *c, out);
            }
        }
        let mut s = String::new();
        text(&self.tree, n, &mut s);
        Some(s.trim().to_string())
    }
}

fn innermost(b: &LayoutBox, x: f32, y: f32) -> Option<NodeId> {
    if x < b.x || y < b.y || x >= b.x + b.w || y >= b.y + b.h {
        return None;
    }
    // Later siblings paint on top, so they win.
    for c in b.children.iter().rev() {
        if let Some(n) = innermost(c, x, y) {
            return Some(n);
        }
    }
    b.node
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

fn add_view(
    tree: &mut Tree,
    handlers: &mut HashMap<NodeId, Handler>,
    parent: NodeId,
    scope: ScopeId,
    v: &View,
) -> Result<(), String> {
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
                    ("on:click", Attr::Handler(h)) => {
                        handlers.insert(id, h.clone());
                    }
                    (n, Attr::Text(t)) => tree.set_attr(id, n, t),
                    (n, Attr::Bare) => tree.set_attr(id, n, ""),
                    _ => {}
                }
            }
            for c in children {
                add_view(tree, handlers, id, scope, c)?;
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
