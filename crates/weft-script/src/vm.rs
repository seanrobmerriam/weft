//! The stack machine. Every instruction costs one unit of fuel; an action that runs out
//! traps, so an endless loop can't freeze a page.

use std::fmt;
use std::rc::Rc;

use crate::compile::{Chunk, Op, Program};
use crate::value::Value;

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
}

impl fmt::Display for Trap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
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
}

impl Env {
    pub fn new(state: Value, props: Value) -> Self {
        Env {
            state,
            props,
            events: Vec::new(),
        }
    }
}

/// The result of an action that ran to completion: the new state and the events it
/// emitted, in order.
#[derive(Debug, Clone, PartialEq)]
pub struct Commit {
    pub state: Value,
    pub events: Vec<Value>,
}

/// Runs compiled code against a program's functions.
pub struct Machine<'p> {
    program: &'p Program,
    fuel: u64,
    depth: usize,
}

impl<'p> Machine<'p> {
    pub fn new(program: &'p Program) -> Self {
        Machine {
            program,
            fuel: DEFAULT_FUEL,
            depth: 0,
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
        })
    }

    /// Evaluates a chunk with the given leading locals and returns its value.
    pub fn run(&mut self, chunk: &Chunk, env: &mut Env, args: Vec<Value>) -> Result<Value, Trap> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            self.depth -= 1;
            return Err(Trap::StackOverflow);
        }
        let result = self.exec(chunk, env, args);
        self.depth -= 1;
        result
    }

    fn exec(&mut self, chunk: &Chunk, env: &mut Env, args: Vec<Value>) -> Result<Value, Trap> {
        let mut locals = args;
        locals.resize(chunk.locals.max(locals.len()), Value::Unit);
        let mut stack: Vec<Value> = Vec::new();
        let mut pc = 0usize;
        while let Some(op) = chunk.code.get(pc) {
            if self.fuel == 0 {
                return Err(Trap::OutOfFuel);
            }
            self.fuel -= 1;
            pc += 1;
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
                Op::Jump(t) => pc = *t as usize,
                Op::JumpIfFalse(t) => {
                    if !matches!(pop(&mut stack), Value::Bool(true)) {
                        pc = *t as usize;
                    }
                }
                Op::JumpIfTrue(t) => {
                    if matches!(pop(&mut stack), Value::Bool(true)) {
                        pc = *t as usize;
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
                    let callee = &self.program.fns[*func as usize];
                    let v = self.run(callee, env, args)?;
                    stack.push(v);
                }
                Op::Emit { event, argc } => {
                    let args = take(&mut stack, *argc);
                    env.events.push(Value::Ctor(*event, Rc::new(args)));
                }
                Op::NoMatch => return Err(Trap::NoMatch),
            }
        }
        Ok(stack.pop().unwrap_or(Value::Unit))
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
