//! Runs a module's `tests` blocks headless, on the runtime with the test host.
//!
//! Action and effect tests run: `given props`, `given state`, `send`, `expect`,
//! `resolve`, `advance` and `forall` properties. Commands never run for real: a test
//! sees them as data in `commands` and `pending`, finishes them with `resolve`, and fires
//! timers with `advance`. Tests that render are reported as skipped until the renderer
//! exists.

mod host;
mod layout;
mod show;

pub use host::TestHost;
pub use layout::{layout_module, render_module};

use weft_runtime::{Attr, Envelope, InstanceId, Runtime, View};
use weft_script::{
    Env, Machine, Program, ScreenItem, Trap, Value, compile, compile_expr, find_on_screen,
};
use weft_types::Diagnostic;
use weft_types::hir::{BinOp, Component, Expr, ExprKind, Module, Step, Test};

/// How one test ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Passed,
    Failed(String),
    /// The test needs an engine part from a later slice.
    Skipped(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestResult {
    /// The component the test is for.
    pub component: String,
    pub name: String,
    pub outcome: Outcome,
}

#[derive(Debug, Clone, Default)]
pub struct Report {
    pub results: Vec<TestResult>,
}

impl Report {
    pub fn count(&self, f: impl Fn(&Outcome) -> bool) -> usize {
        self.results.iter().filter(|r| f(&r.outcome)).count()
    }
}

/// How many values a property tries before it passes.
pub const PROPERTY_CASES: usize = 100;

/// Checks a module and runs every test in it.
pub fn run_module(src: &str) -> Result<Report, Diagnostic> {
    let module = weft_types::check(src)?;
    let program = compile(&module);
    let mut report = Report::default();
    for suite in &module.suites {
        let comp = &module.components[suite.component];
        for test in &suite.tests {
            let outcome = match &test.skip {
                Some(why) => Outcome::Skipped(why.clone()),
                None => Runner {
                    src,
                    module: &module,
                    program: &program,
                    comp_index: suite.component,
                    comp,
                }
                .run(test),
            };
            report.results.push(TestResult {
                component: comp.name.clone(),
                name: test.name.clone(),
                outcome,
            });
        }
    }
    Ok(report)
}

struct Runner<'a> {
    src: &'a str,
    module: &'a Module,
    program: &'a Program,
    comp_index: usize,
    comp: &'a Component,
}

/// One run of a test: the runtime, and the instance once it has mounted.
struct Case<'a> {
    rt: Runtime<'a, TestHost>,
    prop_overrides: Vec<Option<Value>>,
    id: Option<InstanceId>,
}

impl<'a> Runner<'a> {
    fn run(&self, test: &Test) -> Outcome {
        let foralls: Vec<_> = test
            .steps
            .iter()
            .filter_map(|s| match s {
                Step::Forall {
                    local,
                    name,
                    lo,
                    hi,
                } => Some((*local, name.clone(), lo, hi)),
                _ => None,
            })
            .collect();
        match foralls.as_slice() {
            [] => match self.case(test, &[]) {
                Ok(()) => Outcome::Passed,
                Err(msg) => Outcome::Failed(msg),
            },
            [(local, name, lo, hi)] => {
                let eval_int = |e| match self.eval_alone(e) {
                    Ok(Value::Int(i)) => Ok(i),
                    Ok(other) => Err(format!("a range bound must be an int, found {other}")),
                    Err(m) => Err(m),
                };
                let (lo, hi) = match (eval_int(lo), eval_int(hi)) {
                    (Ok(l), Ok(h)) => (l, h),
                    (Err(m), _) | (_, Err(m)) => return Outcome::Failed(m),
                };
                if hi <= lo {
                    return Outcome::Failed(format!("the range {lo}..{hi} is empty"));
                }
                self.property(test, *local, name, lo, hi)
            }
            _ => Outcome::Failed("only one `forall` per property is supported yet".into()),
        }
    }

    fn property(&self, test: &Test, local: usize, name: &str, lo: i64, hi: i64) -> Outcome {
        let fails = |v: i64| {
            let mut locals = vec![Value::Unit; test.locals];
            locals[local] = Value::Int(v);
            self.case(test, &locals).err()
        };
        for v in samples(lo, hi) {
            if let Some(first) = fails(v) {
                // Shrink toward zero (or the nearest bound) while it still fails.
                let target = 0i64.clamp(lo, hi - 1);
                let (mut v, mut msg) = (v, first);
                loop {
                    let candidates = [target, v - (v - target) / 2, v - (v - target).signum()];
                    let better = candidates
                        .into_iter()
                        .filter(|c| *c != v && (c - target).abs() < (v - target).abs())
                        .find_map(|c| fails(c).map(|m| (c, m)));
                    match better {
                        Some((c, m)) => (v, msg) = (c, m),
                        None => break,
                    }
                }
                return Outcome::Failed(format!("falsified with {name} = {v}: {msg}"));
            }
        }
        Outcome::Passed
    }

    fn case(&self, test: &Test, locals: &[Value]) -> Result<(), String> {
        let mut locals = locals.to_vec();
        locals.resize(test.locals, Value::Unit);
        let mut case = Case {
            rt: Runtime::new(self.program, TestHost::default()),
            prop_overrides: vec![None; self.comp.props.len()],
            id: None,
        };
        for step in &test.steps {
            match step {
                Step::Forall { .. } => {}
                Step::GivenProps(values) => {
                    if case.id.is_some() {
                        return Err("`given props` must come before the component mounts".into());
                    }
                    for (i, e) in values {
                        case.prop_overrides[*i] = Some(self.eval_with(e, &locals, None)?);
                    }
                }
                Step::GivenState(values) => {
                    let id = self.mounted(&mut case)?;
                    let mut state = case.rt.state(id).clone();
                    for (i, e) in values {
                        let v = self.eval_with(e, &locals, Some((&case.rt, id)))?;
                        state.set_path(&[*i as u32], v);
                    }
                    case.rt.set_state(id, state);
                }
                Step::Send { action, args } => {
                    let id = self.mounted(&mut case)?;
                    let mut values = Vec::new();
                    for a in args {
                        values.push(self.eval_with(a, &locals, Some((&case.rt, id)))?);
                    }
                    case.rt.dispatch(Envelope {
                        instance: id,
                        action: *action as u32,
                        args: values,
                    });
                    self.drain(&mut case)?;
                }
                Step::Expect { expr, text } => {
                    let id = self.mounted(&mut case)?;
                    let ctx = Some((&case.rt, id));
                    if self.eval_with(expr, &locals, ctx)? != Value::Bool(true) {
                        return Err(self.explain(expr, text, &locals, ctx));
                    }
                }
                Step::Resolve { name, value } => {
                    let id = self.mounted(&mut case)?;
                    let Some(handle) = case.rt.running_named(id, name) else {
                        return Err(format!("no running command is named `{name}`"));
                    };
                    let result = match value {
                        Some(e) => self.eval_with(e, &locals, Some((&case.rt, id)))?,
                        None => Value::Unit,
                    };
                    case.rt.host.forget(handle);
                    case.rt.complete(handle, result);
                    self.drain(&mut case)?;
                }
                Step::Render(values) => {
                    if case.id.is_some() {
                        return Err(
                            "`render` must come first; the component is already mounted".into()
                        );
                    }
                    for (i, e) in values {
                        case.prop_overrides[*i] = Some(self.eval_with(e, &locals, None)?);
                    }
                    self.mounted(&mut case)?;
                }
                Step::Click(q) => {
                    let id = self.mounted(&mut case)?;
                    let label = match &q.label {
                        Some(e) => match self.eval_with(e, &locals, Some((&case.rt, id)))? {
                            Value::Str(s) => Some(s.to_string()),
                            _ => None,
                        },
                        None => None,
                    };
                    let screen = screen(&case.rt, id)?;
                    let item = find_on_screen(&screen, &q.role, label.as_deref())?;
                    let shown = match &label {
                        Some(l) => format!("{}({l:?})", q.role),
                        None => format!("{}()", q.role),
                    };
                    let Some((action, args)) = &item.click else {
                        return Err(format!("`{shown}` has no `on:click`"));
                    };
                    let mut env = Env::new(case.rt.state(id).clone(), case.rt.props(id).clone());
                    let mut values = Vec::new();
                    for chunk in args {
                        values.push(
                            Machine::new(self.program)
                                .run(chunk, &mut env, vec![Value::Unit])
                                .map_err(|t| format!("the click's arguments trapped with {t}"))?,
                        );
                    }
                    case.rt.dispatch(Envelope {
                        instance: id,
                        action: *action as u32,
                        args: values,
                    });
                    self.drain(&mut case)?;
                }
                Step::Advance(e) => {
                    let id = self.mounted(&mut case)?;
                    let Value::Duration(ms) = self.eval_with(e, &locals, Some((&case.rt, id)))?
                    else {
                        return Err("`advance` takes a duration".into());
                    };
                    let until = case.rt.host.now.saturating_add(ms);
                    while let Some((handle, due)) = case.rt.host.take_due(until) {
                        case.rt.host.now = due;
                        case.rt.complete(handle, Value::Unit);
                        self.drain(&mut case)?;
                    }
                    case.rt.host.now = until;
                }
            }
        }
        Ok(())
    }

    fn drain(&self, case: &mut Case<'_>) -> Result<(), String> {
        case.rt.drain().map_err(|f| {
            let name = &self.comp.actions[f.action as usize].name;
            format!(
                "`{name}` trapped with {}, and its changes were rolled back",
                f.trap
            )
        })
    }

    /// Mounts the component on first use, with props from overrides and defaults.
    fn mounted(&self, case: &mut Case<'_>) -> Result<InstanceId, String> {
        if let Some(id) = case.id {
            return Ok(id);
        }
        let compiled = &self.program.components[self.comp_index];
        let mut props = Vec::new();
        for (i, p) in self.comp.props.iter().enumerate() {
            let v = match (&case.prop_overrides[i], &compiled.prop_defaults[i]) {
                (Some(v), _) => v.clone(),
                (None, Some(chunk)) => {
                    let mut env = Env::new(Value::record(vec![]), Value::record(vec![]));
                    Machine::new(self.program)
                        .run(chunk, &mut env, vec![])
                        .map_err(|t| format!("the default of `{}` trapped with {t}", p.name))?
                }
                (None, None) => {
                    return Err(format!(
                        "the required prop `{}` has no value; add it with `given props`",
                        p.name
                    ));
                }
            };
            props.push(v);
        }
        let id = case
            .rt
            .mount(self.comp_index, Value::record(props))
            .map_err(|t| format!("a state initializer trapped with {t}"))?;
        case.id = Some(id);
        Ok(id)
    }

    fn eval_alone(&self, e: &Expr) -> Result<Value, String> {
        self.eval_with(e, &[], None)
    }

    /// Evaluates a test expression, with the instance's state, props, events and commands
    /// in view once it has mounted.
    fn eval_with(
        &self,
        e: &Expr,
        locals: &[Value],
        inst: Option<(&Runtime<'_, TestHost>, InstanceId)>,
    ) -> Result<Value, String> {
        let mut env = Env::new(Value::record(vec![]), Value::record(vec![]));
        if let Some((rt, id)) = inst {
            env.state = rt.state(id).clone();
            env.props = rt.props(id).clone();
            env.events = rt.last_events(id).to_vec();
            env.commands = rt.last_commands(id).to_vec();
            env.pending = rt.pending(id);
            match screen(rt, id) {
                Ok(items) => env.screen = items,
                Err(e) => env.screen_error = Some(e),
            }
        }
        let chunk = compile_expr(e, locals.len());
        Machine::new(self.program)
            .run(&chunk, &mut env, locals.to_vec())
            .map_err(|t| match t {
                Trap::Query(m) => m,
                t => format!("trapped with {t}"),
            })
    }

    /// Why an expectation failed: for a comparison, what its left side was.
    fn explain(
        &self,
        expr: &Expr,
        text: &str,
        locals: &[Value],
        inst: Option<(&Runtime<'_, TestHost>, InstanceId)>,
    ) -> String {
        if let ExprKind::Binary(BinOp::Eq | BinOp::Ne, left, _) = &expr.kind {
            if let Ok(v) = self.eval_with(left, locals, inst) {
                let left_text = self
                    .src
                    .get(left.span.start..left.span.end)
                    .unwrap_or("")
                    .trim();
                let shown = show::show(&v, &left.ty, self.module, self.comp);
                return format!("expected `{text}`, but `{left_text}` was {shown}");
            }
        }
        format!("expected `{text}`")
    }
}

/// What a render test can see: every element in the instance's view, by role (its tag)
/// and label.
fn screen(rt: &Runtime<'_, TestHost>, id: InstanceId) -> Result<Vec<ScreenItem>, String> {
    fn text(v: &View) -> String {
        match v {
            View::Text(t) => t.clone(),
            View::Element { children, .. } => children.iter().map(text).collect(),
        }
    }
    fn walk(v: &View, out: &mut Vec<ScreenItem>) {
        if let View::Element {
            tag,
            attrs,
            children,
        } = v
        {
            let content = text(v);
            let label = attrs
                .iter()
                .find_map(|(n, a)| match (n.as_str(), a) {
                    ("label", Attr::Text(t)) => Some(t.clone()),
                    _ => None,
                })
                .unwrap_or_else(|| content.trim().to_string());
            let click = attrs.iter().find_map(|(n, a)| match (n.as_str(), a) {
                ("on:click", Attr::Handler(h)) => Some((h.action, h.args.clone())),
                _ => None,
            });
            out.push(ScreenItem {
                role: tag.clone(),
                label,
                text: content,
                click,
            });
            for c in children {
                walk(c, out);
            }
        }
    }
    let view = rt.view(id).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for v in &view {
        walk(v, &mut out);
    }
    Ok(out)
}

/// The values a property tries: the bounds and the values near zero, then a fixed
/// pseudo-random spread, so runs are reproducible.
fn samples(lo: i64, hi: i64) -> Vec<i64> {
    let mut out: Vec<i64> = [lo, hi - 1, 0, 1, -1]
        .into_iter()
        .filter(|v| (lo..hi).contains(v))
        .collect();
    let span = (hi as i128 - lo as i128) as u128;
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    while out.len() < PROPERTY_CASES {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let v = lo as i128 + (x as u128 % span) as i128;
        out.push(v as i64);
    }
    out
}
