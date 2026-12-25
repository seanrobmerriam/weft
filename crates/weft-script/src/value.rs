//! Runtime values. Values are immutable and share structure: cloning is a reference
//! count increment, and an update copies only the path it changes.

use std::fmt;
use std::rc::Rc;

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
        }
    }
}
