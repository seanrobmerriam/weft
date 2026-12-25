//! The typed, name-resolved form of a module that the checker produces and
//! `weft-script` compiles.
//!
//! Records are structural and their fields are kept sorted by name, so a field access
//! resolves to a fixed index. Component state and props are records too.

use std::fmt;

/// A Weft Script type.
#[derive(Debug, Clone, PartialEq)]
pub enum Type {
    Unit,
    Bool,
    Int,
    Float,
    String,
    List(Box<Type>),
    /// `T?`: `none` or a value. Nested optionals are not allowed.
    Optional(Box<Type>),
    /// Fields sorted by name.
    Record(Vec<(String, Type)>),
    /// A nominal union, by index into [`Module::unions`].
    Union(usize, String),
    /// A value whose type is not known yet. Only `event` payloads in templates have it
    /// until the element registry arrives; it is compatible with every type.
    Unknown,
}

impl Type {
    /// Whether a value of type `actual` can be used where `self` is expected.
    pub fn accepts(&self, actual: &Type) -> bool {
        match (self, actual) {
            (Type::Unknown, _) | (_, Type::Unknown) => true,
            (Type::Optional(t), Type::Optional(u)) => t.accepts(u),
            (Type::Optional(t), u) => t.accepts(u),
            (Type::List(t), Type::List(u)) => t.accepts(u),
            (Type::Record(a), Type::Record(b)) => {
                a.len() == b.len()
                    && a.iter()
                        .zip(b)
                        .all(|((n, t), (m, u))| n == m && t.accepts(u))
            }
            (Type::Union(a, _), Type::Union(b, _)) => a == b,
            (a, b) => a == b,
        }
    }

    /// Sorts record fields into canonical order.
    pub fn record(mut fields: Vec<(String, Type)>) -> Type {
        fields.sort_by(|a, b| a.0.cmp(&b.0));
        Type::Record(fields)
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Type::Unit => write!(f, "()"),
            Type::Bool => write!(f, "bool"),
            Type::Int => write!(f, "int"),
            Type::Float => write!(f, "float"),
            Type::String => write!(f, "string"),
            Type::List(t) => write!(f, "{t}[]"),
            Type::Optional(t) => write!(f, "{t}?"),
            Type::Record(fields) => {
                write!(f, "{{ ")?;
                for (i, (n, t)) in fields.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{n}: {t}")?;
                }
                write!(f, " }}")
            }
            Type::Union(_, name) => write!(f, "{name}"),
            Type::Unknown => write!(f, "_"),
        }
    }
}

/// A byte range in the source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

/// A checked module.
#[derive(Debug, Clone, Default)]
pub struct Module {
    pub unions: Vec<UnionDef>,
    pub fns: Vec<FnDef>,
    pub components: Vec<Component>,
    pub suites: Vec<TestSuite>,
}

#[derive(Debug, Clone)]
pub struct UnionDef {
    pub name: String,
    pub variants: Vec<Variant>,
}

#[derive(Debug, Clone)]
pub struct Variant {
    pub name: String,
    pub fields: Vec<Type>,
}

#[derive(Debug, Clone)]
pub struct FnDef {
    pub name: String,
    pub params: Vec<(String, Type)>,
    pub ret: Type,
    pub body: Expr,
    /// Local slots the body needs, parameters first.
    pub locals: usize,
}

#[derive(Debug, Clone)]
pub struct Component {
    pub name: String,
    /// Sorted by name; a prop's index is its position here.
    pub props: Vec<Prop>,
    /// Sorted by name; a state field's index is its position here.
    pub state: Vec<StateField>,
    pub events: Vec<EventDecl>,
    /// The union of this component's outgoing events, for tests to compare against.
    pub event_union: usize,
    pub actions: Vec<Action>,
}

impl Component {
    pub fn props_type(&self) -> Type {
        Type::Record(
            self.props
                .iter()
                .map(|p| (p.name.clone(), p.ty.clone()))
                .collect(),
        )
    }

    pub fn state_type(&self) -> Type {
        Type::Record(
            self.state
                .iter()
                .map(|s| (s.name.clone(), s.ty.clone()))
                .collect(),
        )
    }
}

#[derive(Debug, Clone)]
pub struct Prop {
    pub name: String,
    pub ty: Type,
    /// A constant expression; a prop without a default is required.
    pub default: Option<Expr>,
}

#[derive(Debug, Clone)]
pub struct StateField {
    pub name: String,
    pub ty: Type,
    /// Evaluated once at mount; may read props.
    pub init: Expr,
}

#[derive(Debug, Clone)]
pub struct EventDecl {
    pub name: String,
    pub params: Vec<(String, Type)>,
}

#[derive(Debug, Clone)]
pub struct Action {
    pub name: String,
    pub params: Vec<(String, Type)>,
    pub body: Vec<Stmt>,
    pub locals: usize,
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub ty: Type,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Lit {
    Unit,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Concat,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    Lit(Lit),
    Local(usize),
    State(usize),
    Prop(usize),
    /// The whole state record (tests only).
    StateRecord,
    /// The whole props record (tests only).
    PropsRecord,
    /// The events the last action emitted (tests only).
    Events,
    /// Field access by index into the sorted record.
    Field(Box<Expr>, usize),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Call(usize, Vec<Expr>),
    Ctor {
        union: usize,
        variant: usize,
        args: Vec<Expr>,
    },
    List(Vec<Expr>),
    /// Field values in sorted order.
    Record(Vec<Expr>),
    /// `{ ...base, f: v }`: a base record with some fields replaced (by sorted index).
    Update(Box<Expr>, Vec<(usize, Expr)>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
    Match(Box<Expr>, Vec<Arm>),
    /// `let` bindings followed by a value.
    Block(Vec<(usize, Expr)>, Box<Expr>),
}

#[derive(Debug, Clone)]
pub struct Arm {
    pub pat: Pattern,
    pub guard: Option<Expr>,
    pub body: Expr,
}

#[derive(Debug, Clone)]
pub enum Pattern {
    Wildcard,
    Bind(usize),
    Lit(Lit),
    Ctor {
        variant: usize,
        fields: Vec<Pattern>,
    },
    /// `some(p)` on an optional.
    Some(Box<Pattern>),
}

#[derive(Debug, Clone)]
pub enum Stmt {
    /// `field.path op= value` on the draft state. `op` is `None` for plain `=`.
    Assign {
        root: usize,
        path: Vec<usize>,
        op: Option<BinOp>,
        value: Expr,
    },
    Let(usize, Expr),
    Emit(usize, Vec<Expr>),
    If(Expr, Vec<Stmt>, Vec<Stmt>),
    Expr(Expr),
}

/// Tests for one component.
#[derive(Debug, Clone)]
pub struct TestSuite {
    pub component: usize,
    pub tests: Vec<Test>,
}

#[derive(Debug, Clone)]
pub struct Test {
    pub name: String,
    pub property: bool,
    pub steps: Vec<Step>,
    pub locals: usize,
    /// Why the test can't run yet, if it needs an engine part from a later slice.
    pub skip: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Step {
    GivenProps(Vec<(usize, Expr)>),
    GivenState(Vec<(usize, Expr)>),
    Send {
        action: usize,
        args: Vec<Expr>,
    },
    Expect {
        expr: Expr,
        text: String,
    },
    /// `forall local: int in lo..hi` (half-open).
    Forall {
        local: usize,
        name: String,
        lo: Expr,
        hi: Expr,
    },
}
