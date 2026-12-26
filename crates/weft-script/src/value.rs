//! Runtime values. Values are immutable and share structure: cloning is a reference
//! count increment, and an update copies only the path it changes.

use std::fmt;
use std::rc::Rc;

use weft_types::hir::Policy;

/// A Weft Script value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Unit,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(Rc<str>),
    List(Rc<Vec<Value>>),
    /// Fields in sorted-name order, as the checker laid them out.
    Record(Rc<Vec<Value>>),
    /// A union value: its variant index and payload.
    Ctor(u32, Rc<Vec<Value>>),
    /// The absent value of an optional.
    None,
    /// A span of time in milliseconds.
    Duration(i64),
    /// A command: an effect for the runtime to run, and where its result goes.
    Cmd(Rc<CmdValue>),
}

/// A command as data. Two commands are equal when they describe the same effect, the
/// same target message, the same name and the same policy.
#[derive(Debug, Clone, PartialEq)]
pub struct CmdValue {
    pub module: Rc<str>,
    pub op: Rc<str>,
    pub type_args: Vec<Rc<str>>,
    pub args: Vec<Value>,
    pub target: Option<MsgValue>,
    /// Whether the result is passed to the target as its last argument.
    pub pass_result: bool,
    pub name: Option<Rc<str>>,
    pub policy: Policy,
}

/// A message to a component: an action index and its arguments.
#[derive(Debug, Clone, PartialEq)]
pub struct MsgValue {
    pub action: u32,
    pub args: Vec<Value>,
}

/// Shows a duration in the largest unit that divides it.
pub fn show_duration(ms: i64) -> String {
    if ms != 0 && ms % 3_600_000 == 0 {
        format!("{}h", ms / 3_600_000)
    } else if ms != 0 && ms % 60_000 == 0 {
        format!("{}m", ms / 60_000)
    } else if ms != 0 && ms % 1_000 == 0 {
        format!("{}s", ms / 1_000)
    } else {
        format!("{ms}ms")
    }
}

impl Value {
    pub fn record(fields: Vec<Value>) -> Value {
        Value::Record(Rc::new(fields))
    }

    pub fn list(items: Vec<Value>) -> Value {
        Value::List(Rc::new(items))
    }

    /// Replaces the value at `path` inside nested records, copying only along the path.
    pub fn set_path(&mut self, path: &[u32], value: Value) {
        match path.split_first() {
            None => *self = value,
            Some((&i, rest)) => {
                if let Value::Record(fields) = self {
                    Rc::make_mut(fields)[i as usize].set_path(rest, value);
                }
            }
        }
    }

    /// The field at `index` of a record.
    pub fn field(&self, index: u32) -> Option<&Value> {
        match self {
            Value::Record(f) => f.get(index as usize),
            _ => None,
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Unit => write!(f, "()"),
            Value::Bool(b) => write!(f, "{b}"),
            Value::Int(i) => write!(f, "{i}"),
            Value::Float(x) => write!(f, "{x:?}"),
            Value::Str(s) => write!(f, "{s:?}"),
            Value::List(items) | Value::Record(items) => {
                let (open, close) = if matches!(self, Value::List(_)) {
                    ("[", "]")
                } else {
                    ("{ ", " }")
                };
                write!(f, "{open}")?;
                for (i, v) in items.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{v}")?;
                }
                write!(f, "{close}")
            }
            Value::Ctor(v, args) => {
                write!(f, "#{v}")?;
                if !args.is_empty() {
                    write!(f, "(")?;
                    for (i, a) in args.iter().enumerate() {
                        if i > 0 {
                            write!(f, ", ")?;
                        }
                        write!(f, "{a}")?;
                    }
                    write!(f, ")")?;
                }
                Ok(())
            }
            Value::None => write!(f, "none"),
            Value::Duration(ms) => write!(f, "{}", show_duration(*ms)),
            Value::Cmd(c) => {
                write!(f, "{}.{}", c.module, c.op)?;
                if !c.type_args.is_empty() {
                    write!(f, "<{}>", c.type_args.join(", "))?;
                }
                let args: Vec<String> = c.args.iter().map(|a| a.to_string()).collect();
                write!(f, "({})", args.join(", "))?;
                if let Some(t) = &c.target {
                    let args: Vec<String> = t.args.iter().map(|a| a.to_string()).collect();
                    write!(f, " -> #{}({})", t.action, args.join(", "))?;
                }
                if let Some(n) = &c.name {
                    write!(f, " as {n}")?;
                }
                Ok(())
            }
        }
    }
}
