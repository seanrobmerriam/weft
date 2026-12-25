//! Runs a module's `tests` blocks headless.
//!
//! This slice runs action tests: `given props`, `given state`, `send`, `expect` and
//! `forall` properties. Tests that render or resolve commands are reported as skipped
//! until the renderer and the runtime test host exist.

use weft_script::{Machine, Program, Value, compile, compile_expr};
use weft_types::Diagnostic;
use weft_types::hir::{Component, Step, Test};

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
    program: &'a Program,
    comp_index: usize,
    comp: &'a Component,
}

/// A component instance as a test sees it.
struct Instance {
    prop_overrides: Vec<Option<Value>>,
    mounted: Option<(Value, Value)>,
    events: Vec<Value>,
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
                let blank = Value::record(vec![]);
                let eval_int = |e| match self.eval(e, &blank, &blank, &[], &[]) {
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
        let mut inst = Instance {
            prop_overrides: vec![None; self.comp.props.len()],
            mounted: None,
            events: Vec::new(),
        };
        let blank = Value::record(vec![]);
        for step in &test.steps {
            match step {
                Step::Forall { .. } => {}
                Step::GivenProps(values) => {
                    if inst.mounted.is_some() {
                        return Err("`given props` must come before the component mounts".into());
                    }
                    for (i, e) in values {
                        inst.prop_overrides[*i] =
                            Some(self.eval(e, &blank, &blank, &locals, &[])?);
                    }
                }
                Step::GivenState(values) => {
                    let (mut state, props) = self.mounted(&mut inst)?;
                    for (i, e) in values {
                        let v = self.eval(e, &state, &props, &locals, &inst.events)?;
                        state.set_path(&[*i as u32], v);
                    }
                    inst.mounted = Some((state, props));
                }
                Step::Send { action, args } => {
                    let (state, props) = self.mounted(&mut inst)?;
                    let mut values = Vec::new();
                    for a in args {
                        values.push(self.eval(a, &state, &props, &locals, &inst.events)?);
                    }
                    let mut m = Machine::new(self.program);
                    match m.run_action(self.comp_index, *action, &state, &props, values) {
                        Ok(commit) => {
                            inst.mounted = Some((commit.state, props));
                            inst.events = commit.events;
                        }
                        Err(trap) => {
                            let name = &self.comp.actions[*action].name;
                            return Err(format!(
                                "`{name}` trapped with {trap}, and its changes were rolled back"
                            ));
                        }
                    }
                }
                Step::Expect { expr, text } => {
                    let (state, props) = self.mounted(&mut inst)?;
                    match self.eval(expr, &state, &props, &locals, &inst.events)? {
                        Value::Bool(true) => {}
                        _ => return Err(format!("expected `{text}`")),
                    }
                }
            }
        }
        Ok(())
    }

    /// Mounts the component on first use: props from overrides and defaults, then state
    /// from its initializers.
    fn mounted(&self, inst: &mut Instance) -> Result<(Value, Value), String> {
        if let Some(m) = &inst.mounted {
            return Ok(m.clone());
        }
        let blank = Value::record(vec![]);
        let compiled = &self.program.components[self.comp_index];
        let mut props = Vec::new();
        for (i, p) in self.comp.props.iter().enumerate() {
            let v = match (&inst.prop_overrides[i], &compiled.prop_defaults[i]) {
                (Some(v), _) => v.clone(),
                (None, Some(chunk)) => self.run_chunk(chunk, &blank, &blank, &[], &[])?,
                (None, None) => {
                    return Err(format!(
                        "the required prop `{}` has no value; add it with `given props`",
                        p.name
                    ));
                }
            };
            props.push(v);
        }
        let props = Value::record(props);
        let mut state = Vec::new();
        for chunk in &compiled.state_inits {
            state.push(self.run_chunk(chunk, &blank, &props, &[], &[])?);
        }
        let m = (Value::record(state), props);
        inst.mounted = Some(m.clone());
        Ok(m)
    }

    fn eval(
        &self,
        e: &weft_types::hir::Expr,
        state: &Value,
        props: &Value,
        locals: &[Value],
        events: &[Value],
    ) -> Result<Value, String> {
        let chunk = compile_expr(e, locals.len());
        self.run_chunk(&chunk, state, props, locals, events)
    }

    fn run_chunk(
        &self,
        chunk: &weft_script::Chunk,
        state: &Value,
        props: &Value,
        locals: &[Value],
        events: &[Value],
    ) -> Result<Value, String> {
        let mut env = weft_script::Env::new(state.clone(), props.clone());
        env.events = events.to_vec();
        Machine::new(self.program)
            .run(chunk, &mut env, locals.to_vec())
            .map_err(|t| format!("trapped with {t}"))
    }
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
