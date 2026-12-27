//! Name resolution and type checking, from the lossless syntax tree to typed HIR.
//!
//! This slice covers what the Counter needs and the core around it: props, state,
//! events and actions; template interpolations and `on:` messages; `script` types and
//! functions; and action tests. Features that need a later slice of the engine (commands,
//! derived values, stores, lambdas, methods) are reported as not supported yet, so a
//! program is never silently misread.

use std::collections::HashMap;

use weft_syntax::SyntaxKind::{self, *};
use weft_syntax::{SyntaxElement, SyntaxNode, SyntaxToken};

use crate::Diagnostic;
use crate::hir::*;

type R<T = ()> = Result<T, Diagnostic>;

/// Checks a module's source.
pub fn check(src: &str) -> R<Module> {
    let parse = weft_syntax::parse(src)?;
    let root = parse.syntax();
    let mut c = Checker {
        src,
        base: 0,
        module: Module::default(),
        types: HashMap::new(),
        variants: HashMap::new(),
        fns: HashMap::new(),
        comps: Vec::new(),
    };
    let weft = root
        .children()
        .find(|n| n.kind() == ELEMENT)
        .expect("the parser guarantees a root element");
    c.module(&weft)?;
    Ok(c.module)
}

/// What a type name refers to.
#[derive(Clone)]
enum TypeDecl {
    Union(usize),
    Alias(SyntaxNode),
    Resolved(Type),
}

/// A component's signature, known before its bodies are checked.
struct CompInfo {
    name: String,
    props: Vec<(String, Type)>,
    state: Vec<(String, Type)>,
    events: Vec<EventDecl>,
    event_union: usize,
    actions: Vec<(String, Vec<(String, Type)>)>,
    /// Names given with `do ... as name`, and the type each yields once it is known.
    commands: Vec<(String, Option<Type>)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ctx {
    /// Prop defaults: no names but functions and constructors.
    Const,
    /// State initializers: props are visible.
    StateInit,
    Action,
    Template,
    Test,
    Fn,
}

struct Scope {
    ctx: Ctx,
    comp: Option<usize>,
    locals: Vec<(String, Type, usize)>,
    next: usize,
}

impl Scope {
    fn new(ctx: Ctx, comp: Option<usize>) -> Self {
        Scope {
            ctx,
            comp,
            locals: Vec::new(),
            next: 0,
        }
    }

    fn bind(&mut self, name: &str, ty: Type) -> usize {
        let slot = self.next;
        self.next += 1;
        self.locals.push((name.to_string(), ty, slot));
        slot
    }

    fn lookup(&self, name: &str) -> Option<(usize, Type)> {
        self.locals
            .iter()
            .rev()
            .find(|(n, _, _)| n == name)
            .map(|(_, t, s)| (*s, t.clone()))
    }
}

struct Checker<'a> {
    src: &'a str,
    /// Added to offsets while checking a fragment parsed from an attribute string.
    base: usize,
    module: Module,
    types: HashMap<String, TypeDecl>,
    variants: HashMap<String, (usize, usize)>,
    fns: HashMap<String, usize>,
    comps: Vec<CompInfo>,
}

// ----- Tree helpers -----

fn tag(el: &SyntaxNode) -> String {
    el.children_with_tokens()
        .filter_map(SyntaxElement::into_token)
        .find(|t| t.kind() == TAG_NAME)
        .map(|t| t.text().to_string())
        .unwrap_or_default()
}

fn child_elements(el: &SyntaxNode) -> impl Iterator<Item = SyntaxNode> {
    el.children().filter(|n| n.kind() == ELEMENT)
}

fn attr_string(el: &SyntaxNode, name: &str) -> Option<String> {
    el.children().filter(|n| n.kind() == ATTR).find_map(|a| {
        let toks = sig_tokens(&a);
        if toks.first().map(|t| t.text()) == Some(name) {
            toks.iter()
                .find(|t| t.kind() == STRING)
                .map(|t| unquote(t.text()))
        } else {
            None
        }
    })
}

fn unquote(s: &str) -> String {
    s.get(1..s.len().saturating_sub(1))
        .unwrap_or("")
        .to_string()
}

fn block_node(el: &SyntaxNode, kind: SyntaxKind) -> Option<SyntaxNode> {
    el.children().find(|n| n.kind() == kind)
}

/// The significant tokens that are direct children of a node.
fn sig_tokens(node: &SyntaxNode) -> Vec<SyntaxToken> {
    node.children_with_tokens()
        .filter_map(SyntaxElement::into_token)
        .filter(|t| !t.kind().is_trivia())
        .collect()
}

fn first_sig_token(node: &SyntaxNode) -> Option<SyntaxToken> {
    node.descendants_with_tokens()
        .filter_map(SyntaxElement::into_token)
        .find(|t| !t.kind().is_trivia())
}

fn ident(node: &SyntaxNode) -> Option<String> {
    sig_tokens(node)
        .into_iter()
        .find(|t| matches!(t.kind(), IDENT | AT_NAME))
        .map(|t| t.text().to_string())
}

fn trimmed_text(node: &SyntaxNode) -> String {
    node.text().to_string().trim().to_string()
}

/// A piece of template content while it is being checked.
enum Part {
    Node(ViewNode),
    Elif(Expr),
    Else,
}

const LATER_RUNTIME: &str = "arrives with the runtime (build order step 3)";

impl<'a> Checker<'a> {
    fn offset(&self, node: &SyntaxNode) -> usize {
        self.base
            + first_sig_token(node).map_or(usize::from(node.text_range().start()), |t| {
                usize::from(t.text_range().start())
            })
    }

    fn err<T>(&self, node: &SyntaxNode, msg: impl Into<String>) -> R<T> {
        Err(Diagnostic::new(self.src, self.offset(node), msg))
    }

    fn span(&self, node: &SyntaxNode) -> Span {
        let start = self.offset(node);
        Span {
            start,
            end: self.base + usize::from(node.text_range().end()),
        }
    }

    fn unsupported<T>(&self, node: &SyntaxNode, what: &str, when: &str) -> R<T> {
        self.err(node, format!("{what} is not supported yet; it {when}"))
    }

    // ----- Module -----

    fn module(&mut self, weft: &SyntaxNode) -> R {
        let items: Vec<SyntaxNode> = child_elements(weft).collect();
        // Script blocks at module level and inside components.
        let mut scripts = Vec::new();
        for item in &items {
            match tag(item).as_str() {
                "script" | "type" => scripts.extend(block_node(item, SCRIPT_BLOCK)),
                "component" => {
                    for b in child_elements(item).filter(|b| tag(b) == "script") {
                        scripts.extend(block_node(&b, SCRIPT_BLOCK));
                    }
                }
                _ => {}
            }
        }
        let type_defs: Vec<SyntaxNode> = scripts
            .iter()
            .flat_map(|s| s.children().filter(|n| n.kind() == TYPE_DEF))
            .collect();
        let fn_defs: Vec<SyntaxNode> = scripts
            .iter()
            .flat_map(|s| s.children().filter(|n| n.kind() == FN_DEF))
            .collect();
        self.declare_types(&type_defs)?;
        self.declare_fns(&fn_defs)?;
        for (i, f) in fn_defs.iter().enumerate() {
            self.fn_body(i, f)?;
        }
        let components: Vec<&SyntaxNode> = items.iter().filter(|i| tag(i) == "component").collect();
        for comp in &components {
            self.declare_component(comp)?;
        }
        for (i, comp) in components.iter().enumerate() {
            self.component_bodies(i, comp)?;
        }
        for item in &items {
            if tag(item) == "tests" {
                self.tests(item)?;
            }
        }
        Ok(())
    }

    // ----- Types -----

    fn declare_types(&mut self, defs: &[SyntaxNode]) -> R {
        // First give every name a declaration so types can refer to each other.
        let mut unions = Vec::new();
        for def in defs {
            let name = ident_after_keyword(def).unwrap_or_default();
            if self.types.contains_key(&name) || builtin_type(&name).is_some() {
                return self.err(def, format!("the type `{name}` is already declared"));
            }
            if def.children().any(|n| n.kind() == TYPE_PARAMS) {
                return self.unsupported(
                    def,
                    "a generic type",
                    "arrives with generics in a later slice",
                );
            }
            let body = def
                .children()
                .last()
                .expect("parser guarantees a type body");
            let is_union = matches!(body.kind(), UNION_TYPE | VARIANT);
            if is_union {
                let idx = self.module.unions.len();
                self.module.unions.push(UnionDef {
                    name: name.clone(),
                    variants: Vec::new(),
                });
                self.types.insert(name, TypeDecl::Union(idx));
                unions.push((idx, body));
            } else {
                self.types.insert(name, TypeDecl::Alias(body));
            }
        }
        for (idx, body) in unions {
            let members: Vec<SyntaxNode> = if body.kind() == UNION_TYPE {
                body.children().collect()
            } else {
                vec![body]
            };
            let mut variants = Vec::new();
            for m in &members {
                let vname = ident(m).unwrap_or_default();
                let fields = match m.kind() {
                    VARIANT => {
                        let mut fs = Vec::new();
                        for t in m.children() {
                            fs.push(self.resolve_type(&t, 0)?);
                        }
                        fs
                    }
                    NAME_TYPE if m.children().next().is_none() => Vec::new(),
                    _ => {
                        return self.err(
                            m,
                            "a union member must be a name, like `Idle` or `Failed(string)`",
                        );
                    }
                };
                if self.variants.contains_key(&vname) {
                    return self.err(m, format!("the variant `{vname}` is already declared"));
                }
                self.variants.insert(vname.clone(), (idx, variants.len()));
                variants.push(Variant {
                    name: vname,
                    fields,
                });
            }
            self.module.unions[idx].variants = variants;
        }
        Ok(())
    }

    fn resolve_type(&mut self, node: &SyntaxNode, depth: usize) -> R<Type> {
        if depth > 32 {
            return self.err(node, "this type refers to itself");
        }
        match node.kind() {
            NAME_TYPE => {
                if let Some(args) = node.children().find(|n| n.kind() == TYPE_ARGS) {
                    let base = ident(node).unwrap_or_default();
                    let mut tys = Vec::new();
                    for a in args.children() {
                        tys.push(self.resolve_type(&a, depth + 1)?);
                    }
                    return match (base.as_str(), tys.as_slice()) {
                        ("Result", [t, e]) => {
                            Ok(Type::Result(Box::new(t.clone()), Box::new(e.clone())))
                        }
                        ("Cmd", [t]) => Ok(Type::Cmd(Box::new(t.clone()))),
                        ("Result", _) => self.err(
                            &args,
                            "`Result` takes two types, like `Result<int, string>`",
                        ),
                        ("Cmd", _) => self.err(&args, "`Cmd` takes one type, like `Cmd<int>`"),
                        _ => self.unsupported(
                            &args,
                            "a generic type",
                            "arrives with generics in a later slice",
                        ),
                    };
                }
                let name = trimmed_text(node);
                if let Some(t) = builtin_type(&name) {
                    return Ok(t);
                }
                if name == "decimal" {
                    return self.unsupported(
                        node,
                        "`decimal`",
                        "arrives with the numeric library in a later slice",
                    );
                }
                match self.types.get(&name).cloned() {
                    Some(TypeDecl::Union(i)) => Ok(Type::Union(i, name)),
                    Some(TypeDecl::Resolved(t)) => Ok(t),
                    Some(TypeDecl::Alias(body)) => {
                        let t = self.resolve_type(&body, depth + 1)?;
                        self.types.insert(name, TypeDecl::Resolved(t.clone()));
                        Ok(t)
                    }
                    None => self.err(node, format!("unknown type `{name}`")),
                }
            }
            ARRAY_TYPE => {
                let inner = node.children().next().expect("array element type");
                Ok(Type::List(Box::new(self.resolve_type(&inner, depth + 1)?)))
            }
            OPTIONAL_TYPE => {
                let inner = node.children().next().expect("optional inner type");
                let t = self.resolve_type(&inner, depth + 1)?;
                if matches!(t, Type::Optional(_)) {
                    return self.err(node, "optional types can't be nested");
                }
                Ok(Type::Optional(Box::new(t)))
            }
            RECORD_TYPE => {
                let mut fields = Vec::new();
                for f in node.children().filter(|n| n.kind() == FIELD_TYPE) {
                    let name = ident(&f).unwrap_or_default();
                    if fields.iter().any(|(n, _)| n == &name) {
                        return self.err(&f, format!("duplicate field `{name}`"));
                    }
                    let mut t =
                        self.resolve_type(&f.children().last().expect("field type"), depth + 1)?;
                    if sig_tokens(&f).iter().any(|t| t.kind() == QUESTION) {
                        t = Type::Optional(Box::new(t));
                    }
                    fields.push((name, t));
                }
                Ok(Type::record(fields))
            }
            PAREN_TYPE => {
                self.resolve_type(&node.children().next().expect("inner type"), depth + 1)
            }
            UNION_TYPE | VARIANT => {
                self.err(node, "declare a union with `type`, then use its name")
            }
            _ => self.err(node, "expected a type"),
        }
    }

    // ----- Functions -----

    fn params(&mut self, list: Option<SyntaxNode>) -> R<Vec<(String, Type)>> {
        let mut out = Vec::new();
        let Some(list) = list else { return Ok(out) };
        for p in list.children().filter(|n| n.kind() == PARAM) {
            let name = ident(&p).unwrap_or_default();
            if out.iter().any(|(n, _)| n == &name) {
                return self.err(&p, format!("duplicate parameter `{name}`"));
            }
            let Some(tnode) = p.children().next() else {
                return self.err(&p, format!("the parameter `{name}` needs a type"));
            };
            if p.children().count() > 1 {
                return self.unsupported(&p, "a parameter default", "arrives in a later slice");
            }
            out.push((name, self.resolve_type(&tnode, 0)?));
        }
        Ok(out)
    }

    fn declare_fns(&mut self, defs: &[SyntaxNode]) -> R {
        for def in defs {
            let name = ident_after_keyword(def).unwrap_or_default();
            if self.fns.contains_key(&name) {
                return self.err(def, format!("the function `{name}` is already declared"));
            }
            if def.children().any(|n| n.kind() == TYPE_PARAMS) {
                return self.unsupported(
                    def,
                    "a generic function",
                    "arrives with generics in a later slice",
                );
            }
            let params = self.params(def.children().find(|n| n.kind() == PARAM_LIST))?;
            let ret_node = def
                .children()
                .filter(|n| n.kind() != PARAM_LIST)
                .find(|n| is_type_kind(n.kind()));
            let ret = match ret_node {
                Some(t) => self.resolve_type(&t, 0)?,
                None => return self.err(def, format!("the function `{name}` needs a return type")),
            };
            self.fns.insert(name.clone(), self.module.fns.len());
            self.module.fns.push(FnDef {
                name,
                params,
                ret,
                body: Expr {
                    kind: ExprKind::Lit(Lit::Unit),
                    ty: Type::Unit,
                    span: Span::default(),
                },
                locals: 0,
            });
        }
        Ok(())
    }

    fn fn_body(&mut self, i: usize, def: &SyntaxNode) -> R {
        let body = def.children().last().expect("function body");
        if body.kind() == BLOCK || is_type_kind(body.kind()) {
            return self.unsupported(
                def,
                "a function with a block body",
                "arrives with server functions (build order step 6)",
            );
        }
        let mut sc = Scope::new(Ctx::Fn, None);
        for (n, t) in self.module.fns[i].params.clone() {
            sc.bind(&n, t);
        }
        let ret = self.module.fns[i].ret.clone();
        let e = self.expr(&body, Some(&ret), &mut sc)?;
        self.expect_type(&body, &ret, &e.ty)?;
        self.module.fns[i].body = e;
        self.module.fns[i].locals = sc.next;
        Ok(())
    }

    // ----- Components -----

    fn declare_component(&mut self, comp: &SyntaxNode) -> R {
        let name = attr_string(comp, "name").unwrap_or_default();
        if name.is_empty() {
            return self.err(comp, "a component needs a `name`");
        }
        if self.comps.iter().any(|c| c.name == name) {
            return self.err(comp, format!("the component `{name}` is already declared"));
        }
        let mut props = Vec::new();
        let mut state = Vec::new();
        let mut events = Vec::new();
        let mut actions = Vec::new();
        for b in child_elements(comp) {
            match tag(&b).as_str() {
                "props" => props = self.field_types(&b)?,
                "state" => state = self.field_types(&b)?,
                "events" => {
                    if let Some(list) = block_node(&b, EVENT_LIST) {
                        for ev in list.children().filter(|n| n.kind() == EVENT_DECL) {
                            let ename = ident(&ev).unwrap_or_default();
                            if events.iter().any(|e: &EventDecl| e.name == ename) {
                                return self.err(&ev, format!("duplicate event `{ename}`"));
                            }
                            let params =
                                self.params(ev.children().find(|n| n.kind() == PARAM_LIST))?;
                            events.push(EventDecl {
                                name: ename,
                                params,
                            });
                        }
                    }
                }
                "actions" => {
                    if let Some(list) = block_node(&b, ACTION_LIST) {
                        for a in list.children().filter(|n| n.kind() == ACTION) {
                            let aname = ident(&a).unwrap_or_default();
                            if aname.starts_with('@') {
                                return self.unsupported(&a, "a lifecycle handler", LATER_RUNTIME);
                            }
                            if actions.iter().any(|(n, _): &(String, _)| n == &aname) {
                                return self.err(&a, format!("duplicate action `{aname}`"));
                            }
                            let params =
                                self.params(a.children().find(|n| n.kind() == PARAM_LIST))?;
                            actions.push((aname, params));
                        }
                    }
                }
                "derived" | "uses" | "subscriptions" | "shortcuts" => {
                    return self.unsupported(&b, &format!("`<{}>`", tag(&b)), LATER_RUNTIME);
                }
                _ => {}
            }
        }
        for (n, _) in &state {
            if props.iter().any(|(p, _): &(String, Type)| p == n) {
                return self.err(comp, format!("`{n}` is both a prop and a state field"));
            }
        }
        props.sort_by(|a, b| a.0.cmp(&b.0));
        state.sort_by(|a, b| a.0.cmp(&b.0));
        let event_union = self.module.unions.len();
        self.module.unions.push(UnionDef {
            name: format!("{name}.Event"),
            variants: events
                .iter()
                .map(|e| Variant {
                    name: e.name.clone(),
                    fields: e.params.iter().map(|(_, t)| t.clone()).collect(),
                })
                .collect(),
        });
        let mut commands: Vec<(String, Option<Type>)> = Vec::new();
        for b in child_elements(comp).filter(|b| tag(b) == "actions") {
            for n in b.descendants().filter(|n| n.kind() == CMD_NAME) {
                let cname = sig_tokens(&n)
                    .get(1)
                    .map(|t| t.text().to_string())
                    .unwrap_or_default();
                if !commands.iter().any(|(c, _)| c == &cname) {
                    commands.push((cname, None));
                }
            }
        }
        self.comps.push(CompInfo {
            name,
            props,
            state,
            events,
            event_union,
            actions,
            commands,
        });
        Ok(())
    }

    fn field_types(&mut self, el: &SyntaxNode) -> R<Vec<(String, Type)>> {
        let mut out = Vec::new();
        if let Some(list) = block_node(el, FIELD_LIST) {
            for f in list.children().filter(|n| n.kind() == FIELD) {
                let name = ident(&f).unwrap_or_default();
                if out.iter().any(|(n, _): &(String, Type)| n == &name) {
                    return self.err(&f, format!("duplicate field `{name}`"));
                }
                let tnode = f.children().next().expect("field type");
                out.push((name, self.resolve_type(&tnode, 0)?));
            }
        }
        Ok(out)
    }

    /// The initializer or default of each field in a block, by name.
    fn field_values(el: &SyntaxNode) -> HashMap<String, (SyntaxNode, Option<SyntaxNode>)> {
        let mut out = HashMap::new();
        if let Some(list) = block_node(el, FIELD_LIST) {
            for f in list.children().filter(|n| n.kind() == FIELD) {
                let name = ident(&f).unwrap_or_default();
                out.insert(name, (f.clone(), f.children().nth(1)));
            }
        }
        out
    }

    fn component_bodies(&mut self, ci: usize, comp: &SyntaxNode) -> R {
        let blocks: Vec<SyntaxNode> = child_elements(comp).collect();
        let find = |t: &str| blocks.iter().find(|b| tag(b) == t).cloned();
        // Props.
        let mut props = Vec::new();
        let prop_values = find("props")
            .map(|b| Self::field_values(&b))
            .unwrap_or_default();
        for (name, ty) in self.comps[ci].props.clone() {
            let default = match prop_values.get(&name).and_then(|(_, v)| v.clone()) {
                Some(v) => {
                    let mut sc = Scope::new(Ctx::Const, Some(ci));
                    let e = self.expr(&v, Some(&ty), &mut sc)?;
                    self.expect_type(&v, &ty, &e.ty)?;
                    Some(e)
                }
                None => None,
            };
            props.push(Prop { name, ty, default });
        }
        // State.
        let mut state = Vec::new();
        let state_values = find("state")
            .map(|b| Self::field_values(&b))
            .unwrap_or_default();
        for (name, ty) in self.comps[ci].state.clone() {
            let (field, value) = state_values.get(&name).cloned().expect("declared field");
            let Some(v) = value else {
                return self.err(
                    &field,
                    format!("the state field `{name}` needs an initial value"),
                );
            };
            let mut sc = Scope::new(Ctx::StateInit, Some(ci));
            let e = self.expr(&v, Some(&ty), &mut sc)?;
            self.expect_type(&v, &ty, &e.ty)?;
            state.push(StateField { name, ty, init: e });
        }
        // Actions.
        let mut actions = Vec::new();
        if let Some(list) = find("actions").and_then(|b| block_node(&b, ACTION_LIST)) {
            for (ai, a) in list.children().filter(|n| n.kind() == ACTION).enumerate() {
                let (name, params) = self.comps[ci].actions[ai].clone();
                let mut sc = Scope::new(Ctx::Action, Some(ci));
                for (n, t) in &params {
                    sc.bind(n, t.clone());
                }
                let body_node = a.children().last().expect("action body");
                let mut body = Vec::new();
                if body_node.kind() == PARAM_LIST {
                    return self.err(&a, "expected an action body");
                }
                if body_node.kind() == BLOCK {
                    self.stmt_block(&body_node, &mut sc, &mut body)?;
                } else {
                    self.stmt(&body_node, &mut sc, &mut body)?;
                }
                actions.push(Action {
                    name,
                    params,
                    body,
                    locals: sc.next,
                });
            }
        }
        // Template.
        let template = match find("template") {
            Some(t) => self.template(&t, ci)?,
            None => Vec::new(),
        };
        let info = &self.comps[ci];
        self.module.components.push(Component {
            name: info.name.clone(),
            props,
            state,
            events: info.events.clone(),
            event_union: info.event_union,
            actions,
            commands: info
                .commands
                .iter()
                .map(|(n, t)| (n.clone(), t.clone().unwrap_or(Type::Unknown)))
                .collect(),
            template,
        });
        Ok(())
    }

    // ----- Templates -----

    /// Checks a template element's content and returns it as view nodes.
    fn template(&mut self, el: &SyntaxNode, ci: usize) -> R<Vec<ViewNode>> {
        let mut out = Vec::new();
        for part in self.content(el, ci, false)? {
            if let Part::Node(n) = part {
                out.push(n);
            }
        }
        Ok(out)
    }

    /// An element's content in order. Inside an `<if>`, `<elif>` and `<else>` come back
    /// as split points.
    fn content(&mut self, el: &SyntaxNode, ci: usize, in_if: bool) -> R<Vec<Part>> {
        let mut out = Vec::new();
        let mut text = String::new();
        for child in el.children_with_tokens() {
            match child {
                SyntaxElement::Token(t) => {
                    if matches!(t.kind(), TEXT | WHITESPACE) {
                        text.push_str(t.text());
                    }
                }
                SyntaxElement::Node(n) => {
                    if !matches!(n.kind(), INTERP | ELEMENT) {
                        continue;
                    }
                    if !text.is_empty() {
                        out.push(Part::Node(ViewNode::Text(std::mem::take(&mut text))));
                    }
                    if n.kind() == INTERP {
                        let mut sc = Scope::new(Ctx::Template, Some(ci));
                        let e = self.interp(&n, &mut sc)?;
                        out.push(Part::Node(ViewNode::Value(self.shown(&n, e))));
                        continue;
                    }
                    match tag(&n).as_str() {
                        "elif" if in_if => out.push(Part::Elif(self.if_test(&n, ci)?)),
                        "else" if in_if => out.push(Part::Else),
                        _ => out.push(Part::Node(self.view_element(&n, ci)?)),
                    }
                }
            }
        }
        if !text.is_empty() {
            out.push(Part::Node(ViewNode::Text(text)));
        }
        Ok(out)
    }

    /// An expression shown as text: a string as it is, anything else through `show`.
    fn shown(&self, node: &SyntaxNode, e: Expr) -> Expr {
        if e.ty == Type::String {
            return e;
        }
        self.mk(
            node,
            ExprKind::Interp(vec![InterpPart::Value(e)]),
            Type::String,
        )
    }

    fn view_element(&mut self, el: &SyntaxNode, ci: usize) -> R<ViewNode> {
        let name = tag(el);
        let later = matches!(name.as_str(), "each" | "match" | "case" | "fill" | "slot")
            || name.starts_with(|c: char| c.is_ascii_uppercase());
        if later {
            // Bindings introduced by control elements are checked with the renderer.
            return Ok(ViewNode::Later {
                what: name,
                span: self.span(el),
            });
        }
        if name == "if" {
            return self.view_if(el, ci);
        }
        if matches!(name.as_str(), "elif" | "else") {
            return self.err(el, format!("`<{name}>` belongs inside an `<if>`"));
        }
        let mut attrs = Vec::new();
        for a in el.children().filter(|n| n.kind() == ATTR) {
            attrs.push(self.template_attr(&a, ci)?);
        }
        Ok(ViewNode::Element(ViewElement {
            tag: name,
            attrs,
            children: self.template(el, ci)?,
            span: self.span(el),
        }))
    }

    fn view_if(&mut self, el: &SyntaxNode, ci: usize) -> R<ViewNode> {
        let mut arms = vec![(self.if_test(el, ci)?, Vec::new())];
        let mut otherwise: Option<Vec<ViewNode>> = None;
        for part in self.content(el, ci, true)? {
            match part {
                Part::Elif(_) | Part::Else if otherwise.is_some() => {
                    return self.err(el, "`<else />` must be the last branch of an `<if>`");
                }
                Part::Elif(test) => arms.push((test, Vec::new())),
                Part::Else => otherwise = Some(Vec::new()),
                Part::Node(n) => match &mut otherwise {
                    Some(o) => o.push(n),
                    None => arms.last_mut().expect("an arm").1.push(n),
                },
            }
        }
        Ok(ViewNode::If {
            arms,
            otherwise: otherwise.unwrap_or_default(),
        })
    }

    /// The `test={...}` of an `<if>` or `<elif>`, which must be a `bool`.
    fn if_test(&mut self, el: &SyntaxNode, ci: usize) -> R<Expr> {
        let Some(attr) = el
            .children()
            .filter(|n| n.kind() == ATTR)
            .find(|a| sig_tokens(a).first().map(|t| t.text()) == Some("test"))
        else {
            return self.err(el, format!("`<{}>` needs `test={{...}}`", tag(el)));
        };
        let Some(interp) = attr.children().find(|n| n.kind() == INTERP) else {
            return self.err(
                &attr,
                "`test` takes a braced expression, like `test={ready}`",
            );
        };
        let inner = interp.children().next().expect("interpolated expression");
        let mut sc = Scope::new(Ctx::Template, Some(ci));
        let e = self.expr(&inner, Some(&Type::Bool), &mut sc)?;
        self.expect_type(&inner, &Type::Bool, &e.ty)?;
        Ok(e)
    }

    fn interp(&mut self, interp: &SyntaxNode, sc: &mut Scope) -> R<Expr> {
        let inner = interp.children().next().expect("interpolated expression");
        self.expr(&inner, None, sc)
    }

    fn template_attr(&mut self, attr: &SyntaxNode, ci: usize) -> R<ViewAttr> {
        let toks = sig_tokens(attr);
        let name = toks
            .first()
            .map(|t| t.text().to_string())
            .unwrap_or_default();
        let value = if let Some(interp) = attr.children().find(|n| n.kind() == INTERP) {
            let mut sc = Scope::new(Ctx::Template, Some(ci));
            let e = if name.starts_with("class:") {
                let inner = interp.children().next().expect("interpolated expression");
                let e = self.expr(&inner, Some(&Type::Bool), &mut sc)?;
                self.expect_type(&inner, &Type::Bool, &e.ty)?;
                e
            } else {
                self.interp(&interp, &mut sc)?
            };
            ViewAttrValue::Expr(e)
        } else if let Some(tok) = toks.iter().find(|t| t.kind() == STRING) {
            let text = unquote(tok.text());
            if name.starts_with("on:") {
                let base = usize::from(tok.text_range().start()) + 1;
                let parsed = weft_syntax::parse_expression(&text)
                    .map_err(|e| Diagnostic::new(self.src, base + e.offset, e.message))?;
                let root = parsed.syntax();
                let msg = root.children().next().expect("message expression");
                let saved = self.base;
                self.base = base;
                let mut sc = Scope::new(Ctx::Template, Some(ci));
                sc.bind("event", Type::Unknown);
                let result = self.message(&msg, ci, &mut sc);
                self.base = saved;
                let (action, args) = result?;
                ViewAttrValue::Handler { action, args }
            } else {
                ViewAttrValue::Text(text)
            }
        } else {
            ViewAttrValue::Bare
        };
        Ok(ViewAttr { name, value })
    }

    /// A message expression: an action name, optionally applied to arguments.
    fn message(&mut self, node: &SyntaxNode, ci: usize, sc: &mut Scope) -> R<(usize, Vec<Expr>)> {
        let (callee, args) = match node.kind() {
            NAME_REF => (node.clone(), None),
            CALL_EXPR => {
                let mut ch = node.children();
                let callee = ch.next().expect("callee");
                (callee, ch.next())
            }
            _ => {
                return self.err(
                    node,
                    "expected a message: an action name, optionally with arguments",
                );
            }
        };
        if callee.kind() != NAME_REF {
            return self.err(
                node,
                "expected a message: an action name, optionally with arguments",
            );
        }
        let name = ident(&callee).unwrap_or_default();
        let comp = &self.comps[ci];
        let Some(ai) = comp.actions.iter().position(|(n, _)| n == &name) else {
            let known: Vec<_> = comp.actions.iter().map(|(n, _)| format!("`{n}`")).collect();
            return self.err(
                &callee,
                format!(
                    "`{name}` is not a message of `{}`; its messages are {}",
                    comp.name,
                    if known.is_empty() {
                        "none".to_string()
                    } else {
                        known.join(", ")
                    }
                ),
            );
        };
        let params = comp.actions[ai].1.clone();
        let args = self.args(node, args, &params, &format!("the message `{name}`"), sc)?;
        Ok((ai, args))
    }

    fn args(
        &mut self,
        at: &SyntaxNode,
        list: Option<SyntaxNode>,
        params: &[(String, Type)],
        what: &str,
        sc: &mut Scope,
    ) -> R<Vec<Expr>> {
        let nodes: Vec<SyntaxNode> = list.map(|l| l.children().collect()).unwrap_or_default();
        if nodes.len() != params.len() {
            return self.err(
                at,
                format!(
                    "{what} takes {} value{}, but {} {} given",
                    params.len(),
                    if params.len() == 1 { "" } else { "s" },
                    nodes.len(),
                    if nodes.len() == 1 { "was" } else { "were" }
                ),
            );
        }
        let mut out = Vec::new();
        for (n, (_, t)) in nodes.iter().zip(params) {
            if n.kind() == NAMED_ARG {
                return self.unsupported(n, "a named argument", "arrives in a later slice");
            }
            let e = self.expr(n, Some(t), sc)?;
            self.expect_type(n, t, &e.ty)?;
            out.push(e);
        }
        Ok(out)
    }

    // ----- Statements -----

    fn stmt_block(&mut self, block: &SyntaxNode, sc: &mut Scope, out: &mut Vec<Stmt>) -> R {
        let mark = sc.locals.len();
        for s in block.children() {
            self.stmt(&s, sc, out)?;
        }
        sc.locals.truncate(mark);
        Ok(())
    }

    fn stmt(&mut self, node: &SyntaxNode, sc: &mut Scope, out: &mut Vec<Stmt>) -> R {
        match node.kind() {
            ASSIGN_STMT => out.push(self.assign(node, sc)?),
            LET_STMT => {
                let name = sig_tokens(node)
                    .into_iter()
                    .filter(|t| t.kind() == IDENT)
                    .nth(1)
                    .map(|t| t.text().to_string())
                    .unwrap_or_default();
                let mut nodes: Vec<SyntaxNode> = node.children().collect();
                let value = nodes.pop().expect("let value");
                let declared = match nodes.first() {
                    Some(t) => Some(self.resolve_type(t, 0)?),
                    None => None,
                };
                let e = self.expr(&value, declared.as_ref(), sc)?;
                let ty = match declared {
                    Some(t) => {
                        self.expect_type(&value, &t, &e.ty)?;
                        t
                    }
                    None => e.ty.clone(),
                };
                let slot = sc.bind(&name, ty);
                out.push(Stmt::Let(slot, e));
            }
            EMIT_STMT => {
                let Some(ci) = sc.comp else {
                    return self.err(node, "`emit` is only allowed in a component's actions");
                };
                let name = sig_tokens(node)
                    .into_iter()
                    .filter(|t| t.kind() == IDENT)
                    .nth(1)
                    .map(|t| t.text().to_string())
                    .unwrap_or_default();
                let comp = &self.comps[ci];
                let Some(ei) = comp.events.iter().position(|e| e.name == name) else {
                    return self.err(
                        node,
                        format!(
                            "`{name}` is not an event of `{}`; declare it in `<events>`",
                            comp.name
                        ),
                    );
                };
                let params = comp.events[ei].params.clone();
                let args = self.args(
                    node,
                    node.children().find(|n| n.kind() == ARG_LIST),
                    &params,
                    &format!("the event `{name}`"),
                    sc,
                )?;
                out.push(Stmt::Emit(ei, args));
            }
            EXPR_STMT => {
                let inner = node.children().next().expect("expression");
                if inner.kind() == IF_EXPR {
                    out.push(self.if_stmt(&inner, sc)?);
                } else {
                    let e = self.expr(&inner, None, sc)?;
                    out.push(Stmt::Expr(e));
                }
            }
            DO_STMT => {
                if sc.ctx != Ctx::Action {
                    return self.err(node, "`do` is only allowed in a component's actions");
                }
                let inner = node.children().next().expect("command");
                let e = self.expr(&inner, None, sc)?;
                let Type::Cmd(result) = &e.ty else {
                    return self.err(
                        &inner,
                        format!(
                            "`do` takes a command, like `time.after(1s)`; found `{}`",
                            e.ty
                        ),
                    );
                };
                let has_target = matches!(&e.kind, ExprKind::BindCmd(_, b) if b.target.is_some());
                if **result != Type::Unit && !has_target {
                    return self.err(
                        &inner,
                        format!("this command yields `{result}`; send the result to a message with `-> message`"),
                    );
                }
                out.push(Stmt::Do(e));
            }
            CANCEL_STMT => {
                let name = sig_tokens(node)
                    .get(1)
                    .map(|t| t.text().to_string())
                    .unwrap_or_default();
                let Some(ci) = sc.comp.filter(|_| sc.ctx == Ctx::Action) else {
                    return self.err(node, "`cancel` is only allowed in a component's actions");
                };
                if !self.comps[ci].commands.iter().any(|(c, _)| c == &name) {
                    return self.err(
                        node,
                        format!("no command is named `{name}`; name one with `do ... as {name}`"),
                    );
                }
                out.push(Stmt::Cancel(name));
            }
            REPLY_STMT => {
                return self.unsupported(
                    node,
                    "`reply`",
                    "arrives with workers (build order step 7)",
                );
            }
            RETURN_STMT | BIND_STMT => {
                return self.unsupported(
                    node,
                    "a task statement",
                    "arrives with server functions (build order step 6)",
                );
            }
            _ => return self.err(node, "expected a statement"),
        }
        Ok(())
    }

    fn if_stmt(&mut self, node: &SyntaxNode, sc: &mut Scope) -> R<Stmt> {
        let mut ch = node.children();
        let cond_node = ch.next().expect("condition");
        let cond = self.expr(&cond_node, Some(&Type::Bool), sc)?;
        self.expect_type(&cond_node, &Type::Bool, &cond.ty)?;
        let mut then = Vec::new();
        self.stmt_block(&ch.next().expect("then block"), sc, &mut then)?;
        let mut els = Vec::new();
        if let Some(e) = ch.next() {
            if e.kind() == IF_EXPR {
                els.push(self.if_stmt(&e, sc)?);
            } else {
                self.stmt_block(&e, sc, &mut els)?;
            }
        }
        Ok(Stmt::If(cond, then, els))
    }

    fn assign(&mut self, node: &SyntaxNode, sc: &mut Scope) -> R<Stmt> {
        let mut ch = node.children();
        let place = ch.next().expect("place");
        let value_node = ch.next().expect("value");
        let op_tok = sig_tokens(node)
            .into_iter()
            .find(|t| {
                matches!(
                    t.kind(),
                    EQ | PLUS_EQ | MINUS_EQ | STAR_EQ | SLASH_EQ | CONCAT_EQ
                )
            })
            .expect("assignment operator");
        // Walk the place down to its root name.
        let mut fields = Vec::new();
        let mut cur = place.clone();
        while cur.kind() == FIELD_EXPR {
            fields.push(
                sig_tokens(&cur)
                    .last()
                    .map(|t| t.text().to_string())
                    .unwrap_or_default(),
            );
            cur = cur.children().next().expect("field base");
        }
        fields.reverse();
        if cur.kind() != NAME_REF {
            return self.err(
                &place,
                "you can only assign to a state field or a field inside one",
            );
        }
        let root_name = ident(&cur).unwrap_or_default();
        if sc.lookup(&root_name).is_some() {
            return self.err(
                &cur,
                format!("`{root_name}` is a local value; locals can't be reassigned"),
            );
        }
        let Some(ci) = sc.comp.filter(|_| sc.ctx == Ctx::Action) else {
            return self.err(&cur, "state can only be assigned in a component's actions");
        };
        let comp = &self.comps[ci];
        let Some(root) = comp.state.iter().position(|(n, _)| n == &root_name) else {
            if comp.props.iter().any(|(n, _)| n == &root_name) {
                return self.err(
                    &cur,
                    format!("`{root_name}` is a prop; props are read-only inside the component"),
                );
            }
            return self.err(&cur, format!("unknown state field `{root_name}`"));
        };
        let mut ty = comp.state[root].1.clone();
        let mut path = Vec::new();
        for f in &fields {
            let Type::Record(rf) = &ty else {
                return self.err(&place, format!("`{ty}` has no field `{f}`"));
            };
            let Some(i) = rf.iter().position(|(n, _)| n == f) else {
                return self.err(&place, format!("`{ty}` has no field `{f}`"));
            };
            path.push(i);
            ty = rf[i].1.clone();
        }
        let op = match op_tok.kind() {
            EQ => None,
            PLUS_EQ => Some(BinOp::Add),
            MINUS_EQ => Some(BinOp::Sub),
            STAR_EQ => Some(BinOp::Mul),
            SLASH_EQ => Some(BinOp::Div),
            _ => Some(BinOp::Concat),
        };
        let value = self.expr(&value_node, Some(&ty), sc)?;
        match op {
            None => self.expect_type(&value_node, &ty, &value.ty)?,
            Some(op) => {
                let result = self.binary_type(node, op, &ty, &value.ty)?;
                self.expect_type(&value_node, &ty, &result)?;
            }
        }
        Ok(Stmt::Assign {
            root,
            path,
            op,
            value,
        })
    }

    // ----- Expressions -----

    fn expect_type(&self, node: &SyntaxNode, expected: &Type, actual: &Type) -> R {
        if expected.accepts(actual) {
            Ok(())
        } else {
            self.err(node, format!("expected `{expected}`, found `{actual}`"))
        }
    }

    fn mk(&self, node: &SyntaxNode, kind: ExprKind, ty: Type) -> Expr {
        Expr {
            kind,
            ty,
            span: self.span(node),
        }
    }

    fn expr(&mut self, node: &SyntaxNode, expected: Option<&Type>, sc: &mut Scope) -> R<Expr> {
        match node.kind() {
            LITERAL
                if sig_tokens(node).first().is_some_and(|t| {
                    t.kind() == STRING && (t.text().starts_with('`') || t.text().contains("${"))
                }) =>
            {
                self.interp_string(node, sc)
            }
            LITERAL => self.literal(node, expected),
            NAME_REF => self.name(node, sc),
            PAREN_EXPR => {
                let inner = node.children().next().expect("inner");
                let mut e = self.expr(&inner, expected, sc)?;
                e.span = self.span(node);
                Ok(e)
            }
            PREFIX_EXPR => {
                let op = sig_tokens(node)[0].kind();
                let inner_node = node.children().next().expect("operand");
                let inner = self.expr(&inner_node, None, sc)?;
                let (op, ty) = match (op, &inner.ty) {
                    (MINUS, Type::Int | Type::Float | Type::Unknown) => {
                        (UnOp::Neg, inner.ty.clone())
                    }
                    (BANG, Type::Bool | Type::Unknown) => (UnOp::Not, Type::Bool),
                    (MINUS, t) => return self.err(node, format!("can't negate `{t}`")),
                    (_, t) => return self.err(node, format!("`!` needs a `bool`, found `{t}`")),
                };
                Ok(self.mk(node, ExprKind::Unary(op, Box::new(inner)), ty))
            }
            BIN_EXPR => self.binary(node, sc),
            FIELD_EXPR => {
                let base_node = node.children().next().expect("base");
                let field = sig_tokens(node)
                    .last()
                    .map(|t| t.text().to_string())
                    .unwrap_or_default();
                if sc.ctx == Ctx::Test
                    && let Some(q) = self.query(&base_node, sc)?
                {
                    if field != "text" {
                        return self.err(node, format!("a query like `{}()` has `.text`", q.role));
                    }
                    return Ok(self.mk(node, ExprKind::QueryText(Box::new(q)), Type::String));
                }
                let base = self.expr(&base_node, None, sc)?;
                match &base.ty {
                    Type::Record(fields) => match fields.iter().position(|(n, _)| n == &field) {
                        Some(i) => {
                            let ty = fields[i].1.clone();
                            Ok(self.mk(node, ExprKind::Field(Box::new(base), i), ty))
                        }
                        None => self.err(node, format!("`{}` has no field `{field}`", base.ty)),
                    },
                    Type::Unknown => Ok(self.mk(node, ExprKind::Lit(Lit::Unit), Type::Unknown)),
                    t => self.err(node, format!("`{t}` has no field `{field}`")),
                }
            }
            CALL_EXPR => self.call(node, expected, sc),
            LIST_EXPR => {
                let elem_hint = match expected {
                    Some(Type::List(t)) => Some((**t).clone()),
                    _ => None,
                };
                let mut items = Vec::new();
                let mut elem: Option<Type> = elem_hint.clone();
                for c in node.children() {
                    if c.kind() == SPREAD {
                        return self.unsupported(&c, "a list spread", "arrives in a later slice");
                    }
                    let e = self.expr(&c, elem.as_ref(), sc)?;
                    match &elem {
                        Some(t) => self.expect_type(&c, t, &e.ty)?,
                        None => elem = Some(e.ty.clone()),
                    }
                    items.push(e);
                }
                let ty = Type::List(Box::new(elem.unwrap_or(Type::Unknown)));
                Ok(self.mk(node, ExprKind::List(items), ty))
            }
            RECORD_EXPR => self.record(node, expected, sc),
            IF_EXPR => self.if_expr(node, expected, sc),
            MATCH_EXPR => self.match_expr(node, expected, sc),
            BLOCK => self.value_block(node, expected, sc),
            CMD_EXPR => self.bind_cmd(node, sc),
            LAMBDA => self.unsupported(
                node,
                "a lambda",
                "arrives with the collection library in a later slice",
            ),
            GENERIC_EXPR => self.err(node, "type arguments go on a call, like `http.get<T>(url)`"),
            INDEX_EXPR => self.unsupported(
                node,
                "indexing",
                "arrives with the collection library in a later slice",
            ),
            TRY_EXPR => self.unsupported(node, "`?`", "arrives with `Result` in a later slice"),
            MAP_EXPR => self.unsupported(
                node,
                "a map",
                "arrives with the collection library in a later slice",
            ),
            ELEMENT => self.unsupported(
                node,
                "markup inside an expression",
                "arrives with the renderer (build order step 5)",
            ),
            _ => self.err(node, "expected an expression"),
        }
    }

    fn literal(&self, node: &SyntaxNode, expected: Option<&Type>) -> R<Expr> {
        let tok = sig_tokens(node).into_iter().next().expect("literal token");
        let text = tok.text();
        let (lit, ty) = match tok.kind() {
            NUMBER => {
                let digits: String = text.chars().filter(|c| *c != '_').collect();
                let suffix: String = digits
                    .chars()
                    .skip_while(|c| c.is_ascii_digit() || *c == '.')
                    .collect();
                if suffix == "d" {
                    return self.unsupported(
                        node,
                        "`decimal`",
                        "arrives with the numeric library in a later slice",
                    );
                }
                if !suffix.is_empty() {
                    let factor = match suffix.as_str() {
                        "ms" => 1,
                        "s" => 1_000,
                        "m" => 60_000,
                        "h" => 3_600_000,
                        _ => {
                            return self.err(
                                node,
                                format!("unknown unit `{suffix}`; durations use ms, s, m or h"),
                            );
                        }
                    };
                    let number = &digits[..digits.len() - suffix.len()];
                    let Some(ms) = number
                        .parse::<i64>()
                        .ok()
                        .and_then(|n| n.checked_mul(factor))
                    else {
                        return self.err(
                            node,
                            "a duration must be a whole number of its unit that fits in 64 bits",
                        );
                    };
                    return Ok(self.mk(node, ExprKind::Lit(Lit::Duration(ms)), Type::Duration));
                }
                if digits.contains('.') {
                    match digits.parse::<f64>() {
                        Ok(f) => (Lit::Float(f), Type::Float),
                        Err(_) => return self.err(node, "invalid number"),
                    }
                } else {
                    match digits.parse::<i64>() {
                        Ok(i) => (Lit::Int(i), Type::Int),
                        Err(_) => return self.err(node, "this integer doesn't fit in 64 bits"),
                    }
                }
            }
            STRING => {
                if text.starts_with('`') || text.contains("${") {
                    return self.unsupported(
                        node,
                        "string interpolation",
                        "arrives in a later slice",
                    );
                }
                (Lit::Str(unescape(&text[1..text.len() - 1])), Type::String)
            }
            DATE => {
                return self.unsupported(
                    node,
                    "a date or time literal",
                    "arrives with time types in a later slice",
                );
            }
            _ => match text {
                "true" => (Lit::Bool(true), Type::Bool),
                "false" => (Lit::Bool(false), Type::Bool),
                _ => {
                    let ty = match expected {
                        Some(Type::Optional(t)) => Type::Optional(t.clone()),
                        _ => Type::Optional(Box::new(Type::Unknown)),
                    };
                    (Lit::None, ty)
                }
            },
        };
        Ok(self.mk(node, ExprKind::Lit(lit), ty))
    }

    fn name(&mut self, node: &SyntaxNode, sc: &mut Scope) -> R<Expr> {
        let name = ident(node).unwrap_or_default();
        if let Some((slot, ty)) = sc.lookup(&name) {
            return Ok(self.mk(node, ExprKind::Local(slot), ty));
        }
        if let Some(ci) = sc.comp {
            let comp = &self.comps[ci];
            if sc.ctx == Ctx::Test {
                match name.as_str() {
                    "state" => {
                        return Ok(self.mk(
                            node,
                            ExprKind::StateRecord,
                            Type::Record(comp.state.clone()),
                        ));
                    }
                    "props" => {
                        return Ok(self.mk(
                            node,
                            ExprKind::PropsRecord,
                            Type::Record(comp.props.clone()),
                        ));
                    }
                    "events" => {
                        let ty = Type::List(Box::new(Type::Union(
                            comp.event_union,
                            format!("{}.Event", comp.name),
                        )));
                        return Ok(self.mk(node, ExprKind::Events, ty));
                    }
                    "commands" | "pending" => {
                        let ty = Type::List(Box::new(Type::Cmd(Box::new(Type::Unknown))));
                        let kind = if name == "commands" {
                            ExprKind::Commands
                        } else {
                            ExprKind::Pending
                        };
                        return Ok(self.mk(node, kind, ty));
                    }
                    _ => {}
                }
            }
            if matches!(sc.ctx, Ctx::Action | Ctx::Template) {
                if let Some(i) = comp.state.iter().position(|(n, _)| n == &name) {
                    let ty = comp.state[i].1.clone();
                    return Ok(self.mk(node, ExprKind::State(i), ty));
                }
            }
            if matches!(sc.ctx, Ctx::Action | Ctx::Template | Ctx::StateInit) {
                if let Some(i) = comp.props.iter().position(|(n, _)| n == &name) {
                    let ty = comp.props[i].1.clone();
                    return Ok(self.mk(node, ExprKind::Prop(i), ty));
                }
            }
            if sc.ctx == Ctx::StateInit && comp.state.iter().any(|(n, _)| n == &name) {
                return self.err(
                    node,
                    format!("state initializers can't read state; `{name}` isn't set yet"),
                );
            }
        }
        if let Some(&(u, v)) = self.variants.get(&name) {
            let union = &self.module.unions[u];
            if !union.variants[v].fields.is_empty() {
                return self.err(
                    node,
                    format!("`{name}` takes {} value(s)", union.variants[v].fields.len()),
                );
            }
            let ty = Type::Union(u, union.name.clone());
            return Ok(self.mk(
                node,
                ExprKind::Ctor {
                    union: u,
                    variant: v,
                    args: Vec::new(),
                },
                ty,
            ));
        }
        self.err(node, format!("unknown name `{name}`"))
    }

    fn call(&mut self, node: &SyntaxNode, expected: Option<&Type>, sc: &mut Scope) -> R<Expr> {
        let mut ch = node.children();
        let callee = ch.next().expect("callee");
        let args = ch.next();
        if matches!(callee.kind(), FIELD_EXPR | GENERIC_EXPR) {
            return self.member_call(node, &callee, args, sc);
        }
        if callee.kind() != NAME_REF {
            return self.err(
                &callee,
                "only named functions and constructors can be called",
            );
        }
        let name = ident(&callee).unwrap_or_default();
        if let Some(&fi) = self.fns.get(&name) {
            let params = self.module.fns[fi].params.clone();
            let ret = self.module.fns[fi].ret.clone();
            let args = self.args(node, args, &params, &format!("`{name}`"), sc)?;
            return Ok(self.mk(node, ExprKind::Call(fi, args), ret));
        }
        // Event constructors, in tests.
        if let (Ctx::Test, Some(ci)) = (sc.ctx, sc.comp) {
            let comp = &self.comps[ci];
            if let Some(ei) = comp.events.iter().position(|e| e.name == name) {
                let union = comp.event_union;
                let uname = format!("{}.Event", comp.name);
                let params = comp.events[ei].params.clone();
                let args = self.args(node, args, &params, &format!("the event `{name}`"), sc)?;
                return Ok(self.mk(
                    node,
                    ExprKind::Ctor {
                        union,
                        variant: ei,
                        args,
                    },
                    Type::Union(union, uname),
                ));
            }
        }
        if let Some(&(u, v)) = self.variants.get(&name) {
            let union = self.module.unions[u].clone();
            let params: Vec<(String, Type)> = union.variants[v]
                .fields
                .iter()
                .map(|t| (String::new(), t.clone()))
                .collect();
            let args = self.args(node, args, &params, &format!("`{name}`"), sc)?;
            return Ok(self.mk(
                node,
                ExprKind::Ctor {
                    union: u,
                    variant: v,
                    args,
                },
                Type::Union(u, union.name),
            ));
        }
        if name == "ok" || name == "err" {
            let is_ok = name == "ok";
            let nodes: Vec<SyntaxNode> = args.map(|a| a.children().collect()).unwrap_or_default();
            let [arg] = nodes.as_slice() else {
                return self.err(node, format!("`{name}` takes one value"));
            };
            let (t, e) = match expected {
                Some(Type::Result(t, e)) => ((**t).clone(), (**e).clone()),
                _ => (Type::Unknown, Type::Unknown),
            };
            let hint = if is_ok { t.clone() } else { e.clone() };
            let v = self.expr(arg, Some(&hint), sc)?;
            self.expect_type(arg, &hint, &v.ty)?;
            let ty = if is_ok {
                Type::Result(Box::new(v.ty.clone()), Box::new(e))
            } else {
                Type::Result(Box::new(t), Box::new(v.ty.clone()))
            };
            return Ok(self.mk(node, ExprKind::ResultCtor(is_ok, Box::new(v)), ty));
        }
        self.err(&callee, format!("unknown function `{name}`"))
    }

    /// `module.op<T>(args)` builds a command; `value.method(args)` calls a built-in method.
    fn member_call(
        &mut self,
        node: &SyntaxNode,
        callee: &SyntaxNode,
        args: Option<SyntaxNode>,
        sc: &mut Scope,
    ) -> R<Expr> {
        let (field, type_args) = if callee.kind() == GENERIC_EXPR {
            let mut ch = callee.children();
            (ch.next().expect("generic base"), ch.next())
        } else {
            (callee.clone(), None)
        };
        if field.kind() != FIELD_EXPR {
            return self.err(
                callee,
                "type arguments go on a command, like `http.get<T>(url)`",
            );
        }
        let base = field.children().next().expect("receiver");
        let op = sig_tokens(&field)
            .last()
            .map(|t| t.text().to_string())
            .unwrap_or_default();
        let module = (base.kind() == NAME_REF)
            .then(|| ident(&base).unwrap_or_default())
            .filter(|m| COMMAND_MODULES.contains(&m.as_str()) && sc.lookup(m).is_none());
        if let Some(module) = module {
            let mut tys = Vec::new();
            if let Some(ta) = &type_args {
                for t in ta.children() {
                    tys.push(self.resolve_type(&t, 0)?);
                }
            }
            let (params, result): (Vec<Type>, Type) =
                match (module.as_str(), op.as_str(), tys.as_slice()) {
                    ("time", "after", []) => (vec![Type::Duration], Type::Unit),
                    ("http", "get", [t]) => (
                        vec![Type::String],
                        Type::Result(Box::new(t.clone()), Box::new(http_error())),
                    ),
                    ("http", "get", _) => {
                        return self.err(
                            callee,
                            "`http.get` takes the response type, like `http.get<Item[]>(url)`",
                        );
                    }
                    _ => {
                        return self.unsupported(
                            callee,
                            &format!("the command `{module}.{op}`"),
                            "arrives in a later slice; `time.after` and `http.get` work now",
                        );
                    }
                };
            let params: Vec<(String, Type)> =
                params.into_iter().map(|t| (String::new(), t)).collect();
            let args = self.args(node, args, &params, &format!("`{module}.{op}`"), sc)?;
            let effect = Effect {
                module,
                op,
                type_args: tys.iter().map(|t| t.to_string()).collect(),
            };
            return Ok(self.mk(
                node,
                ExprKind::Effect(effect, args),
                Type::Cmd(Box::new(result)),
            ));
        }
        if type_args.is_some() {
            return self.err(
                callee,
                "type arguments go on a command, like `http.get<T>(url)`",
            );
        }
        let recv = self.expr(&base, None, sc)?;
        let (builtin, ret) = match (&recv.ty, op.as_str()) {
            (Type::String, "isEmpty") => (Builtin::StrIsEmpty, Type::Bool),
            (Type::String, "length") => (Builtin::StrLength, Type::Int),
            (Type::String, "urlEncode") => (Builtin::StrUrlEncode, Type::String),
            (Type::String, "trim") => (Builtin::StrTrim, Type::String),
            (Type::List(_), "isEmpty") => (Builtin::ListIsEmpty, Type::Bool),
            (Type::List(_), "length") => (Builtin::ListLength, Type::Int),
            (t, m) => {
                return self.unsupported(
                    &field,
                    &format!("the method `{m}` on `{t}`"),
                    "arrives with the standard library in a later slice",
                );
            }
        };
        let given = args.map(|a| a.children().count()).unwrap_or(0);
        if given != 0 {
            return self.err(
                node,
                format!("`{op}` takes no values, but {given} were given"),
            );
        }
        Ok(self.mk(node, ExprKind::Builtin(builtin, vec![recv]), ret))
    }

    /// `cmd -> message(args) as name policy`.
    fn bind_cmd(&mut self, node: &SyntaxNode, sc: &mut Scope) -> R<Expr> {
        let children: Vec<SyntaxNode> = node.children().collect();
        let cmd_node = &children[0];
        let cmd = self.expr(cmd_node, None, sc)?;
        let Type::Cmd(result) = cmd.ty.clone() else {
            return self.err(
                cmd_node,
                format!(
                    "`->` and `as` follow a command, like `time.after(1s)`; found `{}`",
                    cmd.ty
                ),
            );
        };
        let has_arrow = sig_tokens(node).iter().any(|t| t.kind() == THIN_ARROW);
        let mut target = None;
        let mut pass_result = false;
        if has_arrow {
            let msg = &children[1];
            let Some(ci) = sc.comp else {
                return self.err(msg, "a command's message must belong to a component");
            };
            let (callee, arg_list) = match msg.kind() {
                NAME_REF => (msg.clone(), None),
                _ => {
                    let mut ch = msg.children();
                    (ch.next().expect("callee"), ch.next())
                }
            };
            let aname = ident(&callee).unwrap_or_default();
            let comp = &self.comps[ci];
            let Some(ai) = comp.actions.iter().position(|(n, _)| n == &aname) else {
                return self.err(
                    msg,
                    format!("`{aname}` is not a message of `{}`", comp.name),
                );
            };
            let params = comp.actions[ai].1.clone();
            let given = arg_list.as_ref().map(|a| a.children().count()).unwrap_or(0);
            let fixed = if *result == Type::Unit {
                params.clone()
            } else {
                let Some((last, rest)) = params.split_last() else {
                    return self.err(msg, format!("`{aname}` takes no values, so it can't receive this command's `{result}`"));
                };
                if !last.1.accepts(&result) {
                    return self.err(
                        msg,
                        format!(
                            "`{aname}` receives `{}` last, but this command yields `{result}`",
                            last.1
                        ),
                    );
                }
                if given != rest.len() {
                    return self.err(
                        msg,
                        format!("`{aname}` takes {} value(s) before the command's result, but {given} were given", rest.len()),
                    );
                }
                pass_result = true;
                rest.to_vec()
            };
            let args = self.args(msg, arg_list, &fixed, &format!("the message `{aname}`"), sc)?;
            target = Some((ai, args));
        }
        let mut name = None;
        let mut policy = Policy::Latest;
        if let Some(n) = children.iter().find(|n| n.kind() == CMD_NAME) {
            let toks = sig_tokens(n);
            let cname = toks
                .get(1)
                .map(|t| t.text().to_string())
                .unwrap_or_default();
            policy = match toks.get(2).map(|t| t.text()) {
                Some("first") => Policy::First,
                Some("queue") => Policy::Queue,
                _ => Policy::Latest,
            };
            if let (Ctx::Action, Some(ci)) = (sc.ctx, sc.comp) {
                if let Some(entry) = self.comps[ci]
                    .commands
                    .iter_mut()
                    .find(|(c, _)| c == &cname)
                {
                    match &entry.1 {
                        Some(t) if !t.accepts(&result) || !result.accepts(t) => {
                            let t = t.clone();
                            return self.err(n, format!("the command `{cname}` yields `{result}` here but `{t}` elsewhere"));
                        }
                        _ => entry.1 = Some((*result).clone()),
                    }
                }
            }
            name = Some(cname);
        }
        let binding = CmdBinding {
            target,
            pass_result,
            name,
            policy,
        };
        Ok(self.mk(
            node,
            ExprKind::BindCmd(Box::new(cmd), Box::new(binding)),
            Type::Cmd(result),
        ))
    }

    /// A string with `${...}` parts.
    fn interp_string(&mut self, node: &SyntaxNode, sc: &mut Scope) -> R<Expr> {
        let tok = sig_tokens(node).into_iter().next().expect("string token");
        let text = tok.text();
        let inner = &text[1..text.len() - 1];
        let start = usize::from(tok.text_range().start()) + 1;
        let bytes = inner.as_bytes();
        let mut parts = Vec::new();
        let mut lit = String::new();
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'\\' if i + 1 < bytes.len() => {
                    lit.push_str(&unescape(&inner[i..i + 2]));
                    i += 2;
                }
                b'$' if bytes.get(i + 1) == Some(&b'{') => {
                    let open = i + 2;
                    let mut depth = 1;
                    let mut j = open;
                    while j < bytes.len() && depth > 0 {
                        match bytes[j] {
                            b'{' => depth += 1,
                            b'}' => depth -= 1,
                            _ => {}
                        }
                        j += 1;
                    }
                    let src = &inner[open..j - 1];
                    if !lit.is_empty() {
                        parts.push(InterpPart::Text(std::mem::take(&mut lit)));
                    }
                    let base = self.base + start + open;
                    let parsed = weft_syntax::parse_expression(src)
                        .map_err(|e| Diagnostic::new(self.src, base + e.offset, e.message))?;
                    let root = parsed.syntax();
                    let expr_node = root.children().next().expect("interpolated expression");
                    let saved = self.base;
                    self.base = base;
                    let e = self.expr(&expr_node, None, sc);
                    self.base = saved;
                    let e = e?;
                    if !matches!(
                        e.ty,
                        Type::String
                            | Type::Int
                            | Type::Float
                            | Type::Bool
                            | Type::Duration
                            | Type::Unknown
                    ) {
                        let ty = e.ty.clone();
                        self.base = base;
                        let r = self.err(&expr_node, format!("only text, numbers, booleans and durations can go inside `${{}}`; found `{ty}`"));
                        self.base = saved;
                        return r;
                    }
                    parts.push(InterpPart::Value(e));
                    i = j;
                }
                _ => {
                    let ch = inner[i..].chars().next().unwrap_or(' ');
                    lit.push(ch);
                    i += ch.len_utf8();
                }
            }
        }
        if !lit.is_empty() || parts.is_empty() {
            parts.push(InterpPart::Text(lit));
        }
        Ok(self.mk(node, ExprKind::Interp(parts), Type::String))
    }

    fn record(&mut self, node: &SyntaxNode, expected: Option<&Type>, sc: &mut Scope) -> R<Expr> {
        let hint = match expected {
            Some(Type::Record(f)) => Some(f.clone()),
            _ => None,
        };
        let mut base = None;
        let mut fields: Vec<(String, Expr)> = Vec::new();
        for c in node.children() {
            if c.kind() == SPREAD {
                if base.is_some() || !fields.is_empty() {
                    return self.err(&c, "a spread must come first in a record");
                }
                let inner = c.children().next().expect("spread value");
                let e = self.expr(&inner, expected, sc)?;
                if !matches!(e.ty, Type::Record(_)) {
                    return self.err(
                        &inner,
                        format!("only a record can be spread, found `{}`", e.ty),
                    );
                }
                base = Some(e);
                continue;
            }
            let name = ident(&c).unwrap_or_default();
            if fields.iter().any(|(n, _)| n == &name) {
                return self.err(&c, format!("duplicate field `{name}`"));
            }
            let field_hint = hint
                .as_ref()
                .and_then(|h| h.iter().find(|(n, _)| n == &name).map(|(_, t)| t.clone()));
            let e = match c.children().next() {
                Some(v) => self.expr(&v, field_hint.as_ref(), sc)?,
                None => {
                    // `{ name }` is shorthand for `{ name: name }`.
                    self.name(&c, sc)?
                }
            };
            fields.push((name, e));
        }
        if let Some(b) = base {
            let Type::Record(bf) = b.ty.clone() else {
                unreachable!()
            };
            let mut updates = Vec::new();
            for (name, e) in fields {
                let Some(i) = bf.iter().position(|(n, _)| n == &name) else {
                    return self.err(node, format!("`{}` has no field `{name}`", b.ty));
                };
                if !bf[i].1.accepts(&e.ty) {
                    return self.err(
                        node,
                        format!("the field `{name}` is `{}`, found `{}`", bf[i].1, e.ty),
                    );
                }
                updates.push((i, e));
            }
            let ty = b.ty.clone();
            return Ok(self.mk(node, ExprKind::Update(Box::new(b), updates), ty));
        }
        fields.sort_by(|a, b| a.0.cmp(&b.0));
        let ty = Type::Record(
            fields
                .iter()
                .map(|(n, e)| (n.clone(), e.ty.clone()))
                .collect(),
        );
        Ok(self.mk(
            node,
            ExprKind::Record(fields.into_iter().map(|(_, e)| e).collect()),
            ty,
        ))
    }

    fn value_block(
        &mut self,
        node: &SyntaxNode,
        expected: Option<&Type>,
        sc: &mut Scope,
    ) -> R<Expr> {
        let mark = sc.locals.len();
        let stmts: Vec<SyntaxNode> = node.children().collect();
        let Some((last, lets)) = stmts.split_last() else {
            return self.err(node, "a block used as a value needs a final expression");
        };
        let mut bound = Vec::new();
        for s in lets {
            if s.kind() != LET_STMT {
                return self.err(
                    s,
                    "a block used as a value can only hold `let` bindings before its value",
                );
            }
            let mut out = Vec::new();
            self.stmt(s, sc, &mut out)?;
            if let Some(Stmt::Let(slot, e)) = out.pop() {
                bound.push((slot, e));
            }
        }
        if last.kind() != EXPR_STMT {
            return self.err(last, "a block used as a value must end with an expression");
        }
        let value = self.expr(&last.children().next().expect("value"), expected, sc)?;
        sc.locals.truncate(mark);
        let ty = value.ty.clone();
        Ok(self.mk(node, ExprKind::Block(bound, Box::new(value)), ty))
    }

    fn if_expr(&mut self, node: &SyntaxNode, expected: Option<&Type>, sc: &mut Scope) -> R<Expr> {
        let mut ch = node.children();
        let cond_node = ch.next().expect("condition");
        let cond = self.expr(&cond_node, Some(&Type::Bool), sc)?;
        self.expect_type(&cond_node, &Type::Bool, &cond.ty)?;
        let then_node = ch.next().expect("then");
        let then = self.expr(&then_node, expected, sc)?;
        let Some(else_node) = ch.next() else {
            return self.err(node, "an `if` used as a value needs an `else`");
        };
        let els = self.expr(&else_node, Some(&then.ty), sc)?;
        let ty = unify(&then.ty, &els.ty).ok_or(()).or_else(|_| {
            self.err(
                &else_node,
                format!(
                    "the branches of this `if` differ: `{}` and `{}`",
                    then.ty, els.ty
                ),
            )
        })?;
        Ok(self.mk(
            node,
            ExprKind::If(Box::new(cond), Box::new(then), Box::new(els)),
            ty,
        ))
    }

    fn match_expr(
        &mut self,
        node: &SyntaxNode,
        expected: Option<&Type>,
        sc: &mut Scope,
    ) -> R<Expr> {
        let mut ch = node.children();
        let scrut_node = ch.next().expect("scrutinee");
        let scrut = self.expr(&scrut_node, None, sc)?;
        let mut arms = Vec::new();
        let mut ty: Option<Type> = expected.cloned();
        let mut first_ty: Option<Type> = None;
        for arm in ch.filter(|n| n.kind() == MATCH_ARM) {
            let mark = sc.locals.len();
            let mut parts = arm.children();
            let pat_node = parts.next().expect("pattern");
            let pat = self.pattern(&pat_node, &scrut.ty, sc)?;
            let mut next = parts.next().expect("arm body");
            let guard = if next.kind() == GUARD {
                let g = next.children().next().expect("guard");
                let e = self.expr(&g, Some(&Type::Bool), sc)?;
                self.expect_type(&g, &Type::Bool, &e.ty)?;
                next = parts.next().expect("arm body");
                Some(e)
            } else {
                None
            };
            let body = self.expr(&next, ty.as_ref(), sc)?;
            match &first_ty {
                None => {
                    first_ty = Some(body.ty.clone());
                    if ty.is_none() {
                        ty = Some(body.ty.clone());
                    }
                }
                Some(t) => {
                    let Some(u) = unify(t, &body.ty) else {
                        return self.err(
                            &next,
                            format!("this arm is `{}`, but an earlier arm is `{t}`", body.ty),
                        );
                    };
                    first_ty = Some(u);
                }
            }
            sc.locals.truncate(mark);
            arms.push(Arm { pat, guard, body });
        }
        self.exhaustive(node, &scrut.ty, &arms)?;
        let ty = first_ty.unwrap_or(Type::Unknown);
        Ok(self.mk(node, ExprKind::Match(Box::new(scrut), arms), ty))
    }

    fn pattern(&mut self, node: &SyntaxNode, ty: &Type, sc: &mut Scope) -> R<Pattern> {
        match node.kind() {
            WILDCARD_PAT => Ok(Pattern::Wildcard),
            BIND_PAT => {
                let name = ident(node).unwrap_or_default();
                Ok(Pattern::Bind(sc.bind(&name, ty.clone())))
            }
            LITERAL_PAT => {
                let text = trimmed_text(node).replace(char::is_whitespace, "");
                let lit = match (text.as_str(), ty) {
                    ("none", Type::Optional(_)) => Lit::None,
                    ("true", Type::Bool) => Lit::Bool(true),
                    ("false", Type::Bool) => Lit::Bool(false),
                    (t, Type::Int) if t.parse::<i64>().is_ok() => {
                        Lit::Int(t.parse().unwrap_or_default())
                    }
                    (t, Type::String) if t.starts_with('"') && !t.contains("${") => {
                        Lit::Str(unescape(&t[1..t.len() - 1]))
                    }
                    (t, ty) => {
                        return self.err(node, format!("the pattern `{t}` can't match a `{ty}`"));
                    }
                };
                Ok(Pattern::Lit(lit))
            }
            CTOR_PAT => {
                let name = ident(node).unwrap_or_default();
                let subs: Vec<SyntaxNode> = node.children().collect();
                if let Type::Optional(inner) = ty {
                    if name == "some" && subs.len() == 1 {
                        let p = self.pattern(&subs[0], inner, sc)?;
                        return Ok(Pattern::Some(Box::new(p)));
                    }
                }
                if let Type::Result(t, e) = ty {
                    let variant = match name.as_str() {
                        "ok" => 0,
                        "err" => 1,
                        _ => {
                            return self.err(
                                node,
                                format!("a `{ty}` matches `ok(_)` or `err(_)`, not `{name}`"),
                            );
                        }
                    };
                    if subs.len() != 1 {
                        return self.err(node, format!("`{name}` holds one value"));
                    }
                    let inner = if variant == 0 { t } else { e };
                    let p = self.pattern(&subs[0], inner, sc)?;
                    return Ok(Pattern::Ctor {
                        variant,
                        fields: vec![p],
                    });
                }
                let Type::Union(u, uname) = ty else {
                    return self.err(node, format!("the pattern `{name}` can't match a `{ty}`"));
                };
                let union = self.module.unions[*u].clone();
                let Some(v) = union.variants.iter().position(|x| x.name == name) else {
                    return self.err(node, format!("`{name}` is not a variant of `{uname}`"));
                };
                let fields = &union.variants[v].fields;
                if fields.len() != subs.len() {
                    return self.err(
                        node,
                        format!(
                            "`{name}` holds {} value(s), but the pattern has {}",
                            fields.len(),
                            subs.len()
                        ),
                    );
                }
                let mut pats = Vec::new();
                for (s, t) in subs.iter().zip(fields) {
                    pats.push(self.pattern(s, t, sc)?);
                }
                Ok(Pattern::Ctor {
                    variant: v,
                    fields: pats,
                })
            }
            _ => self.unsupported(node, "this pattern", "arrives in a later slice"),
        }
    }

    fn exhaustive(&self, node: &SyntaxNode, ty: &Type, arms: &[Arm]) -> R {
        let unguarded = || arms.iter().filter(|a| a.guard.is_none());
        if unguarded().any(|a| irrefutable(&a.pat)) {
            return Ok(());
        }
        let missing: Vec<String> = match ty {
            Type::Union(u, _) => self.module.unions[*u]
                .variants
                .iter()
                .enumerate()
                .filter(|(v, _)| {
                    !unguarded().any(|a| {
                        matches!(&a.pat, Pattern::Ctor { variant, fields }
                            if variant == v && fields.iter().all(irrefutable))
                    })
                })
                .map(|(_, var)| format!("`{}`", var.name))
                .collect(),
            Type::Result(..) => ["ok", "err"]
                .iter()
                .enumerate()
                .filter(|(v, _)| {
                    !unguarded().any(|a| {
                        matches!(&a.pat, Pattern::Ctor { variant, fields }
                            if variant == v && fields.iter().all(irrefutable))
                    })
                })
                .map(|(_, n)| format!("`{n}(_)`"))
                .collect(),
            Type::Bool => [true, false]
                .iter()
                .filter(|b| {
                    !unguarded().any(|a| matches!(&a.pat, Pattern::Lit(Lit::Bool(x)) if x == *b))
                })
                .map(|b| format!("`{b}`"))
                .collect(),
            Type::Optional(_) => {
                let mut m = Vec::new();
                if !unguarded().any(|a| matches!(a.pat, Pattern::Lit(Lit::None))) {
                    m.push("`none`".to_string());
                }
                if !unguarded().any(|a| matches!(&a.pat, Pattern::Some(p) if irrefutable(p))) {
                    m.push("`some(_)`".to_string());
                }
                m
            }
            _ => vec!["`_`".to_string()],
        };
        if missing.is_empty() {
            Ok(())
        } else {
            self.err(
                node,
                format!(
                    "this match doesn't cover every case; missing {}",
                    missing.join(", ")
                ),
            )
        }
    }

    fn binary(&mut self, node: &SyntaxNode, sc: &mut Scope) -> R<Expr> {
        let mut ch = node.children();
        let l_node = ch.next().expect("left");
        let r_node = ch.next().expect("right");
        let op_tok = sig_tokens(node).into_iter().next().expect("operator");
        let op = match op_tok.kind() {
            PLUS => BinOp::Add,
            MINUS => BinOp::Sub,
            STAR => BinOp::Mul,
            SLASH => BinOp::Div,
            PERCENT => BinOp::Rem,
            EQ2 => BinOp::Eq,
            NEQ => BinOp::Ne,
            LT => BinOp::Lt,
            LTE => BinOp::Le,
            GT => BinOp::Gt,
            GTE => BinOp::Ge,
            AMP2 => BinOp::And,
            PIPE2 => BinOp::Or,
            DOT2 => {
                return self.unsupported(node, "a range", "is only allowed in `forall` for now");
            }
            _ => {
                return self.unsupported(
                    node,
                    &format!("`{}`", op_tok.text()),
                    "arrives in a later slice",
                );
            }
        };
        let l = self.expr(&l_node, None, sc)?;
        let r = self.expr(&r_node, Some(&l.ty), sc)?;
        let ty = self.binary_type(node, op, &l.ty, &r.ty)?;
        Ok(self.mk(node, ExprKind::Binary(op, Box::new(l), Box::new(r)), ty))
    }

    fn binary_type(&self, node: &SyntaxNode, op: BinOp, l: &Type, r: &Type) -> R<Type> {
        use BinOp::*;
        let bad = || {
            self.err::<Type>(
                node,
                format!(
                    "`{}` can't combine `{l}` and `{r}`; values never convert silently",
                    op_symbol(op)
                ),
            )
        };
        match op {
            Add | Sub | Mul | Div | Rem => match (l, r) {
                (Type::Int, Type::Int) => Ok(Type::Int),
                (Type::Float, Type::Float) => Ok(Type::Float),
                (Type::String, Type::String) if op == Add => Ok(Type::String),
                (Type::Unknown, t) | (t, Type::Unknown) => Ok(t.clone()),
                _ => bad(),
            },
            Concat => match (l, r) {
                (Type::List(a), Type::List(b)) if a.accepts(b) => Ok(l.clone()),
                (Type::String, Type::String) => Ok(Type::String),
                _ => bad(),
            },
            Eq | Ne => {
                if l.accepts(r) || r.accepts(l) {
                    Ok(Type::Bool)
                } else {
                    bad()
                }
            }
            Lt | Le | Gt | Ge => match (l, r) {
                (Type::Int, Type::Int)
                | (Type::Float, Type::Float)
                | (Type::String, Type::String) => Ok(Type::Bool),
                (Type::Unknown, _) | (_, Type::Unknown) => Ok(Type::Bool),
                _ => bad(),
            },
            And | Or => match (l, r) {
                (Type::Bool | Type::Unknown, Type::Bool | Type::Unknown) => Ok(Type::Bool),
                _ => bad(),
            },
        }
    }

    // ----- Tests -----

    fn tests(&mut self, el: &SyntaxNode) -> R {
        let target = attr_string(el, "for").unwrap_or_default();
        let Some(ci) = self.comps.iter().position(|c| c.name == target) else {
            return self.err(
                el,
                format!("`<tests for=\"{target}\">` names no component in this module"),
            );
        };
        let mut tests = Vec::new();
        if let Some(block) = block_node(el, TEST_BLOCK) {
            for item in block.children().filter(|n| n.kind() == TEST_ITEM) {
                tests.push(self.test(&item, ci)?);
            }
        }
        let component = self
            .module
            .components
            .iter()
            .position(|c| c.name == target)
            .expect("components are checked before tests");
        self.module.suites.push(TestSuite { component, tests });
        Ok(())
    }

    /// `render Comp(prop: value, ...)`, for the component under test.
    fn render_step(&mut self, call: &SyntaxNode, ci: usize, sc: &mut Scope) -> R<Step> {
        let comp_name = self.comps[ci].name.clone();
        let mut ch = call.children();
        let callee = ch.next();
        let named = call.kind() == CALL_EXPR
            && callee.as_ref().is_some_and(|c| c.kind() == NAME_REF)
            && callee.as_ref().and_then(ident).as_deref() == Some(comp_name.as_str());
        if !named {
            return self.err(
                call,
                format!("this test is for `{comp_name}`; mount it with `render {comp_name}(...)`"),
            );
        }
        let props = self.comps[ci].props.clone();
        let mut values = Vec::new();
        if let Some(args) = ch.next() {
            for a in args.children() {
                if a.kind() != NAMED_ARG {
                    return self.err(&a, "name each prop, like `label: \"Votes\"`");
                }
                let pname = ident(&a).unwrap_or_default();
                let Some(i) = props.iter().position(|(n, _)| n == &pname) else {
                    return self.err(&a, format!("`{comp_name}` has no prop `{pname}`"));
                };
                let v = a.children().next().expect("a value");
                let e = self.expr(&v, Some(&props[i].1), sc)?;
                self.expect_type(&v, &props[i].1, &e.ty)?;
                values.push((i, e));
            }
        }
        Ok(Step::Render(values))
    }

    /// A role query like `button("Increase")` or `heading()`, if `node` is one.
    fn query(&mut self, node: &SyntaxNode, sc: &mut Scope) -> R<Option<Query>> {
        if node.kind() != CALL_EXPR {
            return Ok(None);
        }
        let mut ch = node.children();
        let callee = ch.next().expect("callee");
        if callee.kind() != NAME_REF {
            return Ok(None);
        }
        let role = ident(&callee).unwrap_or_default();
        let lower = role.starts_with(|c: char| c.is_ascii_lowercase());
        if !lower || self.fns.contains_key(&role) {
            return Ok(None);
        }
        let mut label = None;
        if let Some(args) = ch.next() {
            let list: Vec<SyntaxNode> = args.children().collect();
            match &list[..] {
                [] => {}
                [one] if one.kind() != NAMED_ARG => {
                    let e = self.expr(one, Some(&Type::String), sc)?;
                    self.expect_type(one, &Type::String, &e.ty)?;
                    label = Some(e);
                }
                _ => {
                    return self.err(
                        &args,
                        format!("a query takes one label, like `{role}(\"Save\")`"),
                    );
                }
            }
        }
        Ok(Some(Query { role, label }))
    }

    fn test(&mut self, item: &SyntaxNode, ci: usize) -> R<Test> {
        let toks = sig_tokens(item);
        let property = toks.first().map(|t| t.text()) == Some("property");
        let name = toks
            .iter()
            .find(|t| t.kind() == STRING)
            .map(|t| unescape(&t.text()[1..t.text().len() - 1]))
            .unwrap_or_default();
        let body = item
            .children()
            .find(|n| n.kind() == BLOCK)
            .expect("test body");
        let mut sc = Scope::new(Ctx::Test, Some(ci));
        let mut steps = Vec::new();
        // A test that renders uses queries from a later slice; it is recorded as skipped
        // rather than checked against this slice's rules.
        let words: Vec<String> = body
            .children()
            .filter_map(|s| sig_tokens(&s).first().map(|t| t.text().to_string()))
            .collect();
        let skip = if words.iter().any(|w| w == "press") {
            Some("`press` needs keyboard focus, which isn't supported yet".to_string())
        } else {
            None
        };
        if skip.is_some() {
            return Ok(Test {
                name,
                property,
                steps,
                locals: 0,
                skip,
            });
        }
        for s in body.children() {
            if s.kind() == LET_STMT {
                return self.unsupported(&s, "`let` in a test", "arrives in a later slice");
            }
            let word = sig_tokens(&s)
                .first()
                .map(|t| t.text().to_string())
                .unwrap_or_default();
            let exprs: Vec<SyntaxNode> = s.children().collect();
            match word.as_str() {
                "given" => {
                    let which = sig_tokens(&s)
                        .get(1)
                        .map(|t| t.text().to_string())
                        .unwrap_or_default();
                    let rec = &exprs[0];
                    if rec.kind() != RECORD_EXPR {
                        return self.err(
                            rec,
                            format!("`given {which}` takes a record, like `{{ count: 1 }}`"),
                        );
                    }
                    let fields = if which == "props" {
                        self.comps[ci].props.clone()
                    } else {
                        self.comps[ci].state.clone()
                    };
                    let mut values = Vec::new();
                    for f in rec.children() {
                        let fname = ident(&f).unwrap_or_default();
                        let Some(i) = fields.iter().position(|(n, _)| n == &fname) else {
                            return self.err(
                                &f,
                                format!("`{}` has no {which} field `{fname}`", self.comps[ci].name),
                            );
                        };
                        let Some(v) = f.children().next() else {
                            return self.err(&f, format!("give `{fname}` a value"));
                        };
                        let e = self.expr(&v, Some(&fields[i].1), &mut sc)?;
                        self.expect_type(&v, &fields[i].1, &e.ty)?;
                        values.push((i, e));
                    }
                    steps.push(if which == "props" {
                        Step::GivenProps(values)
                    } else {
                        Step::GivenState(values)
                    });
                }
                "send" => {
                    let (action, args) = self.message(&exprs[0], ci, &mut sc)?;
                    steps.push(Step::Send { action, args });
                }
                "expect" => {
                    let e = self.expr(&exprs[0], Some(&Type::Bool), &mut sc)?;
                    self.expect_type(&exprs[0], &Type::Bool, &e.ty)?;
                    steps.push(Step::Expect {
                        expr: e,
                        text: trimmed_text(&exprs[0]),
                    });
                }
                "forall" => {
                    let var = sig_tokens(&s)
                        .get(1)
                        .map(|t| t.text().to_string())
                        .unwrap_or_default();
                    let ty = self.resolve_type(&exprs[0], 0)?;
                    if ty != Type::Int {
                        return self.unsupported(
                            &exprs[0],
                            &format!("a `{ty}` generator"),
                            "arrives in a later slice; use `int`",
                        );
                    }
                    let range = &exprs[1];
                    let is_range = range.kind() == BIN_EXPR
                        && sig_tokens(range).first().is_some_and(|t| t.kind() == DOT2);
                    if !is_range {
                        return self.err(range, "`forall` takes a range, like `-1000..1000`");
                    }
                    let mut bounds = range.children();
                    let (lo_n, hi_n) = (bounds.next().expect("lo"), bounds.next().expect("hi"));
                    let lo = self.expr(&lo_n, Some(&Type::Int), &mut sc)?;
                    self.expect_type(&lo_n, &Type::Int, &lo.ty)?;
                    let hi = self.expr(&hi_n, Some(&Type::Int), &mut sc)?;
                    self.expect_type(&hi_n, &Type::Int, &hi.ty)?;
                    let local = sc.bind(&var, Type::Int);
                    steps.push(Step::Forall {
                        local,
                        name: var,
                        lo,
                        hi,
                    });
                }
                "resolve" => {
                    let cname = sig_tokens(&s)
                        .get(1)
                        .map(|t| t.text().to_string())
                        .unwrap_or_default();
                    let comp = &self.comps[ci];
                    let Some((_, ty)) = comp.commands.iter().find(|(c, _)| c == &cname) else {
                        return self.err(
                            &s,
                            format!("`{}` has no command named `{cname}`", comp.name),
                        );
                    };
                    let ty = ty.clone().unwrap_or(Type::Unknown);
                    let value = match exprs.first() {
                        Some(v) => {
                            let e = self.expr(v, Some(&ty), &mut sc)?;
                            self.expect_type(v, &ty, &e.ty)?;
                            Some(e)
                        }
                        None if ty == Type::Unit || ty == Type::Unknown => None,
                        None => {
                            return self.err(
                                &s,
                                format!("`{cname}` yields `{ty}`; resolve it `with` a value"),
                            );
                        }
                    };
                    steps.push(Step::Resolve { name: cname, value });
                }
                "advance" => {
                    let e = self.expr(&exprs[0], Some(&Type::Duration), &mut sc)?;
                    self.expect_type(&exprs[0], &Type::Duration, &e.ty)?;
                    steps.push(Step::Advance(e));
                }
                "render" => steps.push(self.render_step(&exprs[0], ci, &mut sc)?),
                "click" => match self.query(&exprs[0], &mut sc)? {
                    Some(q) => steps.push(Step::Click(q)),
                    None => {
                        return self
                            .err(&exprs[0], "`click` takes a query, like `button(\"Save\")`");
                    }
                },
                _ => return self.err(&s, "expected a test step"),
            }
        }
        Ok(Test {
            name,
            property,
            steps,
            locals: sc.next,
            skip,
        })
    }
}

fn ident_after_keyword(def: &SyntaxNode) -> Option<String> {
    sig_tokens(def)
        .into_iter()
        .filter(|t| t.kind() == IDENT)
        .nth(1)
        .map(|t| t.text().to_string())
}

fn is_type_kind(k: SyntaxKind) -> bool {
    matches!(
        k,
        NAME_TYPE | ARRAY_TYPE | OPTIONAL_TYPE | RECORD_TYPE | UNION_TYPE | VARIANT | PAREN_TYPE
    )
}

fn builtin_type(name: &str) -> Option<Type> {
    Some(match name {
        "bool" => Type::Bool,
        "int" => Type::Int,
        "float" | "number" => Type::Float,
        "string" => Type::String,
        "duration" => Type::Duration,
        "HttpError" => http_error(),
        _ => return None,
    })
}

fn unify(a: &Type, b: &Type) -> Option<Type> {
    if a.accepts(b) && b.accepts(a) {
        Some(if matches!(a, Type::Unknown) {
            b.clone()
        } else {
            a.clone()
        })
    } else if a.accepts(b) {
        Some(a.clone())
    } else if b.accepts(a) {
        Some(b.clone())
    } else {
        None
    }
}

fn irrefutable(p: &Pattern) -> bool {
    matches!(p, Pattern::Wildcard | Pattern::Bind(_))
}

fn op_symbol(op: BinOp) -> &'static str {
    use BinOp::*;
    match op {
        Add => "+",
        Sub => "-",
        Mul => "*",
        Div => "/",
        Rem => "%",
        Concat => "++",
        Eq => "==",
        Ne => "!=",
        Lt => "<",
        Le => "<=",
        Gt => ">",
        Ge => ">=",
        And => "&&",
        Or => "||",
    }
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(o) => out.push(o),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The error an `http` command yields: `{ message: string, status: int }`.
fn http_error() -> Type {
    Type::record(vec![
        ("message".to_string(), Type::String),
        ("status".to_string(), Type::Int),
    ])
}

/// Runtime modules whose functions build commands.
const COMMAND_MODULES: &[&str] = &[
    "time",
    "http",
    "random",
    "storage",
    "nav",
    "ui",
    "clipboard",
    "socket",
];
