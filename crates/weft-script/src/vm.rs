//! The stack machine. Every instruction costs one unit of fuel; an action that runs out
//! traps, so an endless loop can't freeze a page.

use std::fmt;
use std::rc::Rc;

use weft_types::hir::Builtin;

use crate::compile::{Chunk, Op, Program};
use crate::value::{CmdValue, MsgValue, Value, show_duration};

/// The default instruction budget for one action.
pub const DEFAULT_FUEL: u64 = 1_000_000;
const MAX_DEPTH: usize = 512;

/// Why an action or expression stopped. A trapped action's draft is thrown away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trap {
    IntegerOverflow,
    DivisionByZero,
    OutOfFuel,
    StackOverflow,
    NoMatch,
    /// A render test's query matched no element, or more than one.
    Query(String),
}

impl fmt::Display for Trap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Trap::Query(m) = self {
            return f.write_str(m);
        }
        f.write_str(match self {
            Trap::Query(_) => unreachable!(),
            Trap::IntegerOverflow => "integer overflow",
            Trap::DivisionByZero => "division by zero",
            Trap::OutOfFuel => "ran out of fuel",
            Trap::StackOverflow => "too many nested calls",
            Trap::NoMatch => "no match arm applied",
        })
    }
}

/// What code can read and write while it runs.
#[derive(Debug, Clone)]
pub struct Env {
    /// The component's state, or the draft of it while an action runs.
    pub state: Value,
    pub props: Value,
    /// Events emitted so far (by an action), or the last action's events (in a test).
    pub events: Vec<Value>,
    /// The commands the last action started (tests only).
    pub commands: Vec<Value>,
    /// The commands still running (tests only).
    pub pending: Vec<Value>,
    /// Commands started and cancelled so far by the running action, in order.
    pub cmd_ops: Vec<CmdOp>,
    /// What a render test can see, for its queries.
    pub screen: Vec<ScreenItem>,
    /// Why the screen couldn't be rendered, if it couldn't; queries report it.
    pub screen_error: Option<String>,
}

/// An element a render test's query can find.
#[derive(Debug, Clone)]
pub struct ScreenItem {
    pub role: String,
    /// The `label` attribute, or else the element's text.
    pub label: String,
    pub text: String,
    /// The `on:click` handler: the action and its argument code (reading `event` from
    /// local slot 0).
    pub click: Option<(usize, Vec<Chunk>)>,
}

/// Finds the one element a query names, or says why it can't.
pub fn find_on_screen<'s>(
    screen: &'s [ScreenItem],
    role: &str,
    label: Option<&str>,
) -> Result<&'s ScreenItem, String> {
    let hits: Vec<&ScreenItem> = screen
        .iter()
        .filter(|i| i.role == role && label.is_none_or(|l| i.label == l))
        .collect();
    match (&hits[..], label) {
        ([one], _) => Ok(one),
        ([], None) => Err(format!("no `{role}` is on screen")),
        ([], Some(l)) => Err(format!("no `{role}` labelled {l:?} is on screen")),
        (many, _) => Err(format!(
            "{} `{role}` elements are on screen; give a label, like `{role}({:?})`",
            many.len(),
            many[0].label
        )),
    }
}

/// What an action asked the runtime to do with commands, in the order it asked.
#[derive(Debug, Clone, PartialEq)]
pub enum CmdOp {
    Start(Rc<CmdValue>),
    Cancel(Rc<str>),
}

impl Env {
    pub fn new(state: Value, props: Value) -> Self {
        Env {
            state,
            props,
            events: Vec::new(),
            commands: Vec::new(),
            pending: Vec::new(),
            cmd_ops: Vec::new(),
            screen: Vec::new(),
            screen_error: None,
        }
    }
}

/// The result of an action that ran to completion: the new state and the events it
/// emitted, in order.
#[derive(Debug, Clone, PartialEq)]
pub struct Commit {
    pub state: Value,
    pub events: Vec<Value>,
    /// Commands to start and cancel, in the order the action issued them.
    pub cmd_ops: Vec<CmdOp>,
}

/// Runs compiled code against a program's functions.
pub struct Machine<'p> {
    program: &'p Program,
    fuel: u64,
}

/// One function activation. Calls push a frame instead of recursing in Rust, so deep
/// Weft recursion can't overflow the host's stack.
struct Frame<'c> {
    chunk: &'c Chunk,
    pc: usize,
    locals: Vec<Value>,
    /// Where this frame's part of the value stack begins.
    base: usize,
}

impl<'c> Frame<'c> {
    fn new(chunk: &'c Chunk, mut args: Vec<Value>, base: usize) -> Self {
        args.resize(chunk.locals.max(args.len()), Value::Unit);
        Frame {
            chunk,
            pc: 0,
            locals: args,
            base,
        }
    }
}

impl<'p> Machine<'p> {
    pub fn new(program: &'p Program) -> Self {
        Machine {
            program,
            fuel: DEFAULT_FUEL,
        }
    }

    /// Sets the instruction budget for the next run.
    pub fn with_fuel(mut self, fuel: u64) -> Self {
        self.fuel = fuel;
        self
    }

    /// Runs a component's action on a draft of `state`. On success the draft becomes the
    /// new state; on a trap nothing changes.
    pub fn run_action(
        &mut self,
        component: usize,
        action: usize,
        state: &Value,
        props: &Value,
        args: Vec<Value>,
    ) -> Result<Commit, Trap> {
        let chunk = &self.program.components[component].actions[action];
        let mut env = Env::new(state.clone(), props.clone());
        self.run(chunk, &mut env, args)?;
        Ok(Commit {
            state: env.state,
            events: env.events,
            cmd_ops: env.cmd_ops,
        })
    }

    /// Evaluates a chunk with the given leading locals and returns its value.
    pub fn run<'c>(
        &mut self,
        chunk: &'c Chunk,
        env: &mut Env,
        args: Vec<Value>,
    ) -> Result<Value, Trap>
    where
        'p: 'c,
    {
        let mut frames = vec![Frame::new(chunk, args, 0)];
        let mut stack: Vec<Value> = Vec::new();
        loop {
            let frame = frames.last_mut().expect("a frame is running");
            let chunk = frame.chunk;
            let Some(op) = chunk.code.get(frame.pc) else {
                // Return from this frame.
                let base = frame.base;
                let value = if stack.len() > base {
                    stack.pop().unwrap_or(Value::Unit)
                } else {
                    Value::Unit
                };
                stack.truncate(base);
                frames.pop();
                if frames.is_empty() {
                    return Ok(value);
                }
                stack.push(value);
                continue;
            };
            if self.fuel == 0 {
                return Err(Trap::OutOfFuel);
            }
            self.fuel -= 1;
            frame.pc += 1;
            let locals = &mut frame.locals;
            match op {
                Op::Const(i) => stack.push(chunk.consts[*i as usize].clone()),
                Op::LoadLocal(i) => stack.push(locals[*i as usize].clone()),
                Op::StoreLocal(i) => locals[*i as usize] = pop(&mut stack),
                Op::LoadState(i) => stack.push(field(&env.state, *i)),
                Op::LoadStateRecord => stack.push(env.state.clone()),
                Op::LoadProp(i) => stack.push(field(&env.props, *i)),
                Op::LoadPropsRecord => stack.push(env.props.clone()),
                Op::LoadEvents => stack.push(Value::list(env.events.clone())),
                Op::StoreState(p) => {
                    let v = pop(&mut stack);
                    env.state.set_path(&chunk.paths[*p as usize], v);
                }
                Op::Field(i) => {
                    let v = pop(&mut stack);
                    stack.push(field(&v, *i));
                }
                Op::SetField(i) => {
                    let v = pop(&mut stack);
                    let mut rec = pop(&mut stack);
                    rec.set_path(&[*i], v);
                    stack.push(rec);
                }
                Op::Neg => {
                    let v = pop(&mut stack);
                    stack.push(match v {
                        Value::Int(i) => Value::Int(i.checked_neg().ok_or(Trap::IntegerOverflow)?),
                        Value::Float(f) => Value::Float(-f),
                        other => other,
                    });
                }
                Op::Not => {
                    let v = pop(&mut stack);
                    stack.push(Value::Bool(!matches!(v, Value::Bool(true))));
                }
                Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Rem => {
                    let r = pop(&mut stack);
                    let l = pop(&mut stack);
                    stack.push(arith(op, l, r)?);
                }
                Op::Concat => {
                    let r = pop(&mut stack);
                    let l = pop(&mut stack);
                    stack.push(match (l, r) {
                        (Value::List(mut a), Value::List(b)) => {
                            Rc::make_mut(&mut a).extend(b.iter().cloned());
                            Value::List(a)
                        }
                        (Value::Str(a), Value::Str(b)) => Value::Str(format!("{a}{b}").into()),
                        (l, _) => l,
                    });
                }
                Op::Eq | Op::Ne => {
                    let r = pop(&mut stack);
                    let l = pop(&mut stack);
                    let eq = l == r;
                    stack.push(Value::Bool(if matches!(op, Op::Eq) { eq } else { !eq }));
                }
                Op::Lt | Op::Le | Op::Gt | Op::Ge => {
                    let r = pop(&mut stack);
                    let l = pop(&mut stack);
                    let ord = match (&l, &r) {
                        (Value::Int(a), Value::Int(b)) => a.partial_cmp(b),
                        (Value::Float(a), Value::Float(b)) => a.partial_cmp(b),
                        (Value::Str(a), Value::Str(b)) => a.partial_cmp(b),
                        (Value::Duration(a), Value::Duration(b)) => a.partial_cmp(b),
                        _ => None,
                    };
                    let result = ord.is_some_and(|o| match op {
                        Op::Lt => o.is_lt(),
                        Op::Le => o.is_le(),
                        Op::Gt => o.is_gt(),
                        _ => o.is_ge(),
                    });
                    stack.push(Value::Bool(result));
                }
                Op::Dup => {
                    let v = stack.last().cloned().unwrap_or(Value::Unit);
                    stack.push(v);
                }
                Op::Pop => {
                    stack.pop();
                }
                Op::Jump(t) => frame.pc = *t as usize,
                Op::JumpIfFalse(t) => {
                    if !matches!(pop(&mut stack), Value::Bool(true)) {
                        frame.pc = *t as usize;
                    }
                }
                Op::JumpIfTrue(t) => {
                    if matches!(pop(&mut stack), Value::Bool(true)) {
                        frame.pc = *t as usize;
                    }
                }
                Op::MakeList(n) => {
                    let items = take(&mut stack, *n);
                    stack.push(Value::list(items));
                }
                Op::MakeRecord(n) => {
                    let fields = take(&mut stack, *n);
                    stack.push(Value::record(fields));
                }
                Op::MakeCtor { variant, len } => {
                    let args = take(&mut stack, *len);
                    stack.push(Value::Ctor(*variant, Rc::new(args)));
                }
                Op::TestCtor(v) => {
                    let val = pop(&mut stack);
                    stack.push(Value::Bool(matches!(val, Value::Ctor(x, _) if x == *v)));
                }
                Op::Payload(i) => {
                    let val = pop(&mut stack);
                    let item = match val {
                        Value::Ctor(_, args) => {
                            args.get(*i as usize).cloned().unwrap_or(Value::Unit)
                        }
                        _ => Value::Unit,
                    };
                    stack.push(item);
                }
                Op::Call { func, argc } => {
                    let args = take(&mut stack, *argc);
                    if frames.len() >= MAX_DEPTH {
                        return Err(Trap::StackOverflow);
                    }
                    let callee = &self.program.fns[*func as usize];
                    frames.push(Frame::new(callee, args, stack.len()));
                }
                Op::Emit { event, argc } => {
                    let args = take(&mut stack, *argc);
                    env.events.push(Value::Ctor(*event, Rc::new(args)));
                }
                Op::NoMatch => return Err(Trap::NoMatch),
                Op::MakeEffect(i) => {
                    let spec = &chunk.effects[*i as usize];
                    let args = take(&mut stack, spec.argc);
                    stack.push(Value::Cmd(Rc::new(CmdValue {
                        module: spec.module.clone(),
                        op: spec.op.clone(),
                        type_args: spec.type_args.clone(),
                        args,
                        target: None,
                        pass_result: false,
                        name: None,
                        policy: Default::default(),
                    })));
                }
                Op::BindCmd(i) => {
                    let spec = &chunk.binds[*i as usize];
                    let target = spec.target.map(|(action, argc)| MsgValue {
                        action,
                        args: take(&mut stack, argc),
                    });
                    let Value::Cmd(cmd) = pop(&mut stack) else {
                        unreachable!("the checker only binds commands")
                    };
                    let mut cmd = (*cmd).clone();
                    if target.is_some() {
                        cmd.target = target;
                        cmd.pass_result = spec.pass_result;
                    }
                    if spec.name.is_some() {
                        cmd.name = spec.name.clone();
                        cmd.policy = spec.policy;
                    }
                    stack.push(Value::Cmd(Rc::new(cmd)));
                }
                Op::Do => {
                    if let Value::Cmd(cmd) = pop(&mut stack) {
                        env.cmd_ops.push(CmdOp::Start(cmd));
                    }
                }
                Op::Cancel(i) => {
                    if let Value::Str(name) = &chunk.consts[*i as usize] {
                        env.cmd_ops.push(CmdOp::Cancel(name.clone()));
                    }
                }
                Op::Builtin(b) => {
                    let v = pop(&mut stack);
                    stack.push(builtin(*b, v));
                }
                Op::Show => {
                    let v = pop(&mut stack);
                    stack.push(match v {
                        Value::Str(s) => Value::Str(s),
                        Value::Duration(ms) => Value::Str(show_duration(ms).into()),
                        other => Value::Str(other.to_string().into()),
                    });
                }
                Op::LoadCommands => stack.push(Value::list(env.commands.clone())),
                Op::LoadPending => stack.push(Value::list(env.pending.clone())),
                Op::QueryText { role, labelled } => {
                    let label = if *labelled {
                        match pop(&mut stack) {
                            Value::Str(s) => Some(s),
                            other => unreachable!("a query label is a string, got {other:?}"),
                        }
                    } else {
                        None
                    };
                    let role = match &chunk.consts[*role as usize] {
                        Value::Str(s) => s.clone(),
                        other => unreachable!("a role is a string, got {other:?}"),
                    };
                    if let Some(e) = &env.screen_error {
                        return Err(Trap::Query(e.clone()));
                    }
                    let hit = find_on_screen(&env.screen, &role, label.as_deref())
                        .map_err(Trap::Query)?;
                    stack.push(Value::Str(hit.text.as_str().into()));
                }
            }
        }
    }
}

fn pop(stack: &mut Vec<Value>) -> Value {
    stack.pop().expect("the compiler keeps the stack balanced")
}

fn take(stack: &mut Vec<Value>, n: u32) -> Vec<Value> {
    let at = stack.len() - n as usize;
    stack.split_off(at)
}

fn field(v: &Value, i: u32) -> Value {
    v.field(i).cloned().unwrap_or(Value::Unit)
}

fn arith(op: &Op, l: Value, r: Value) -> Result<Value, Trap> {
    Ok(match (l, r) {
        (Value::Int(a), Value::Int(b)) => {
            let v = match op {
                Op::Add => a.checked_add(b),
                Op::Sub => a.checked_sub(b),
                Op::Mul => a.checked_mul(b),
                Op::Div | Op::Rem if b == 0 => return Err(Trap::DivisionByZero),
                Op::Div => a.checked_div(b),
                _ => a.checked_rem(b),
            };
            Value::Int(v.ok_or(Trap::IntegerOverflow)?)
        }
        (Value::Float(a), Value::Float(b)) => Value::Float(match op {
            Op::Add => a + b,
            Op::Sub => a - b,
            Op::Mul => a * b,
            Op::Div => a / b,
            _ => a % b,
        }),
        (Value::Str(a), Value::Str(b)) => Value::Str(format!("{a}{b}").into()),
        (l, _) => l,
    })
}

fn builtin(b: Builtin, v: Value) -> Value {
    match (b, v) {
        (Builtin::StrIsEmpty, Value::Str(s)) => Value::Bool(s.is_empty()),
        (Builtin::StrLength, Value::Str(s)) => Value::Int(s.chars().count() as i64),
        (Builtin::StrTrim, Value::Str(s)) => Value::Str(s.trim().into()),
        (Builtin::StrUrlEncode, Value::Str(s)) => Value::Str(url_encode(&s).into()),
        (Builtin::ListIsEmpty, Value::List(l)) => Value::Bool(l.is_empty()),
        (Builtin::ListLength, Value::List(l)) => Value::Int(l.len() as i64),
        (_, other) => other,
    }
}

/// Percent-encodes everything but the unreserved characters of RFC 3986.
fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
