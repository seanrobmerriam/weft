//! Rendering a component's template against its current state, as a plain tree.

use std::fmt;

use weft_script::{CAttr, CView, Chunk, Env, Machine, Program, Trap, Value};

/// One node of a rendered template.
#[derive(Debug, Clone, PartialEq)]
pub enum View {
    Element {
        tag: String,
        attrs: Vec<(String, Attr)>,
        children: Vec<View>,
    },
    /// Text with whitespace runs collapsed to one space, and trimmed at the start and end
    /// of its element.
    Text(String),
}

/// A rendered attribute value.
#[derive(Debug, Clone, PartialEq)]
pub enum Attr {
    Bare,
    Text(String),
    Value(Value),
    /// An `on:` handler.
    Handler(Handler),
}

/// An `on:` handler: the action it dispatches and the code for its arguments, which
/// reads `event` from local slot 0.
#[derive(Debug, Clone)]
pub struct Handler {
    pub action: usize,
    pub args: Vec<Chunk>,
}

impl PartialEq for Handler {
    fn eq(&self, other: &Self) -> bool {
        self.action == other.action && self.args.len() == other.args.len()
    }
}

/// Why a template could not be rendered.
#[derive(Debug, Clone, PartialEq)]
pub enum ViewError {
    /// An expression in the template trapped.
    Trap(Trap),
    /// The template uses a feature a later slice renders.
    Later(String),
}

impl fmt::Display for ViewError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ViewError::Trap(t) => write!(f, "the template trapped: {t}"),
            ViewError::Later(what) => write!(
                f,
                "`{what}` in a template is not supported yet; it arrives with the renderer (build order step 5)"
            ),
        }
    }
}

impl std::error::Error for ViewError {}

pub(crate) fn render(
    program: &Program,
    nodes: &[CView],
    state: &Value,
    props: &Value,
) -> Result<Vec<View>, ViewError> {
    let mut r = Renderer {
        program,
        env: Env::new(state.clone(), props.clone()),
    };
    let mut pieces = Vec::new();
    r.nodes(nodes, &mut pieces)?;
    Ok(normalize(pieces))
}

struct Renderer<'p> {
    program: &'p Program,
    env: Env,
}

impl Renderer<'_> {
    fn eval(&mut self, chunk: &Chunk) -> Result<Value, ViewError> {
        Machine::new(self.program)
            .run(chunk, &mut self.env, vec![])
            .map_err(ViewError::Trap)
    }

    fn nodes(&mut self, nodes: &[CView], out: &mut Vec<View>) -> Result<(), ViewError> {
        for n in nodes {
            match n {
                CView::Element {
                    tag,
                    attrs,
                    children,
                } => {
                    let mut rendered = Vec::new();
                    for (name, a) in attrs {
                        let v = match a {
                            CAttr::Bare => Attr::Bare,
                            CAttr::Text(t) => Attr::Text(t.clone()),
                            CAttr::Expr(c) => Attr::Value(self.eval(c)?),
                            CAttr::Handler { action, args } => Attr::Handler(Handler {
                                action: *action,
                                args: args.clone(),
                            }),
                        };
                        rendered.push((name.clone(), v));
                    }
                    let mut kids = Vec::new();
                    self.nodes(children, &mut kids)?;
                    out.push(View::Element {
                        tag: tag.clone(),
                        attrs: rendered,
                        children: normalize(kids),
                    });
                }
                CView::Text(t) => out.push(View::Text(t.clone())),
                CView::Value(c) => match self.eval(c)? {
                    Value::Str(s) => out.push(View::Text(s.to_string())),
                    other => unreachable!("a shown value is a string, got {other:?}"),
                },
                CView::If { arms, otherwise } => {
                    let mut chosen = otherwise;
                    for (test, body) in arms {
                        if self.eval(test)? == Value::Bool(true) {
                            chosen = body;
                            break;
                        }
                    }
                    self.nodes(chosen, out)?;
                }
                CView::Later(what) => return Err(ViewError::Later(what.clone())),
            }
        }
        Ok(())
    }
}

/// Joins adjacent text, collapses whitespace runs to one space, trims the element's
/// leading and trailing whitespace, and drops text that ends up empty.
fn normalize(pieces: Vec<View>) -> Vec<View> {
    let mut out: Vec<View> = Vec::new();
    for p in pieces {
        match (p, out.last_mut()) {
            (View::Text(t), Some(View::Text(prev))) => prev.push_str(&t),
            (p, _) => out.push(p),
        }
    }
    let last = out.len().saturating_sub(1);
    let mut result = Vec::new();
    for (i, p) in out.into_iter().enumerate() {
        match p {
            View::Text(t) => {
                let mut s = collapse(&t);
                if i == 0 {
                    s = s.trim_start().to_string();
                }
                if i == last {
                    s = s.trim_end().to_string();
                }
                if !s.is_empty() {
                    result.push(View::Text(s));
                }
            }
            el => result.push(el),
        }
    }
    result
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
