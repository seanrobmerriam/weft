//! Lowers typed HIR to bytecode.

use weft_types::hir::*;

use std::rc::Rc;

use crate::value::Value;

/// One bytecode instruction for the stack machine.
#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    Const(u32),
    LoadLocal(u32),
    StoreLocal(u32),
    LoadState(u32),
    LoadStateRecord,
    LoadProp(u32),
    LoadPropsRecord,
    LoadEvents,
    /// Pops a value and writes it into the draft state at a path (an index into
    /// [`Chunk::paths`]).
    StoreState(u32),
    Field(u32),
    /// Pops a value, then replaces that field of the record under it.
    SetField(u32),
    Neg,
    Not,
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
    Dup,
    Pop,
    Jump(u32),
    JumpIfFalse(u32),
    JumpIfTrue(u32),
    MakeList(u32),
    MakeRecord(u32),
    MakeCtor {
        variant: u32,
        len: u32,
    },
    /// Pops a union value and pushes whether it is the given variant.
    TestCtor(u32),
    /// Pops a union value and pushes one of its payload values.
    Payload(u32),
    Call {
        func: u32,
        argc: u32,
    },
    /// Pops the arguments and records an outgoing event.
    Emit {
        event: u32,
        argc: u32,
    },
    /// No match arm applied (the checker rules this out for unions).
    NoMatch,
    /// Pops arguments and pushes a command (an index into [`Chunk::effects`]).
    MakeEffect(u32),
    /// Pops target arguments and a command, and pushes the command bound to a target,
    /// a name and a policy (an index into [`Chunk::binds`]).
    BindCmd(u32),
    /// Pops a command and records it to start after the action commits.
    Do,
    /// Records that the named command (a string constant) is cancelled.
    Cancel(u32),
    /// Pops the receiver and pushes a built-in method's result.
    Builtin(Builtin),
    /// Pops a value and pushes it as text, for string interpolation.
    Show,
    LoadCommands,
    LoadPending,
    /// Pops the label if `labelled`, finds the element on screen and pushes its text.
    /// `role` indexes the constants.
    QueryText {
        role: u32,
        labelled: bool,
    },
}

/// A command constructor and how many arguments it takes from the stack.
#[derive(Debug, Clone, PartialEq)]
pub struct EffectSpec {
    pub module: Rc<str>,
    pub op: Rc<str>,
    pub type_args: Vec<Rc<str>>,
    pub argc: u32,
}

/// How a command is bound to its target.
#[derive(Debug, Clone, PartialEq)]
pub struct BindSpec {
    /// The target action and how many arguments the binding gives it.
    pub target: Option<(u32, u32)>,
    pub pass_result: bool,
    pub name: Option<Rc<str>>,
    pub policy: Policy,
}

/// Compiled code for one function body, action, initializer or test expression.
#[derive(Debug, Clone, Default)]
pub struct Chunk {
    pub code: Vec<Op>,
    pub consts: Vec<Value>,
    pub paths: Vec<Vec<u32>>,
    pub effects: Vec<EffectSpec>,
    pub binds: Vec<BindSpec>,
    /// Local slots, including the compiler's temporaries.
    pub locals: usize,
}

/// A compiled component.
#[derive(Debug, Clone)]
pub struct CompiledComponent {
    pub prop_defaults: Vec<Option<Chunk>>,
    pub state_inits: Vec<Chunk>,
    pub actions: Vec<Chunk>,
    /// The compiled template.
    pub view: Vec<CView>,
}

/// A compiled template node.
#[derive(Debug, Clone)]
pub enum CView {
    Element {
        tag: String,
        attrs: Vec<(String, CAttr)>,
        children: Vec<CView>,
    },
    Text(String),
    /// Evaluates to a string.
    Value(Chunk),
    If {
        arms: Vec<(Chunk, Vec<CView>)>,
        otherwise: Vec<CView>,
    },
    /// A template feature a later slice renders.
    Later(String),
}

/// A compiled template attribute.
#[derive(Debug, Clone)]
pub enum CAttr {
    Bare,
    Text(String),
    Expr(Chunk),
    /// An `on:` handler: the action index and argument code, which reads `event` from
    /// local slot 0.
    Handler {
        action: usize,
        args: Vec<Chunk>,
    },
}

fn compile_view(nodes: &[ViewNode]) -> Vec<CView> {
    nodes
        .iter()
        .map(|n| match n {
            ViewNode::Element(e) => CView::Element {
                tag: e.tag.clone(),
                attrs: e
                    .attrs
                    .iter()
                    .map(|a| {
                        let v = match &a.value {
                            ViewAttrValue::Bare => CAttr::Bare,
                            ViewAttrValue::Text(t) => CAttr::Text(t.clone()),
                            ViewAttrValue::Expr(x) => CAttr::Expr(compile_expr(x, 0)),
                            ViewAttrValue::Handler { action, args } => CAttr::Handler {
                                action: *action,
                                args: args.iter().map(|x| compile_expr(x, 1)).collect(),
                            },
                        };
                        (a.name.clone(), v)
                    })
                    .collect(),
                children: compile_view(&e.children),
            },
            ViewNode::Text(t) => CView::Text(t.clone()),
            ViewNode::Value(x) => CView::Value(compile_expr(x, 0)),
            ViewNode::If { arms, otherwise } => CView::If {
                arms: arms
                    .iter()
                    .map(|(t, body)| (compile_expr(t, 0), compile_view(body)))
                    .collect(),
                otherwise: compile_view(otherwise),
            },
            ViewNode::Later { what, .. } => CView::Later(what.clone()),
        })
        .collect()
}

/// A compiled module.
#[derive(Debug, Clone)]
pub struct Program {
    pub fns: Vec<Chunk>,
    pub components: Vec<CompiledComponent>,
}

/// Compiles every function, initializer and action in a module.
pub fn compile(module: &Module) -> Program {
    Program {
        fns: module
            .fns
            .iter()
            .map(|f| compile_expr(&f.body, f.locals))
            .collect(),
        components: module
            .components
            .iter()
            .map(|c| CompiledComponent {
                prop_defaults: c
                    .props
                    .iter()
                    .map(|p| p.default.as_ref().map(|d| compile_expr(d, 0)))
                    .collect(),
                state_inits: c.state.iter().map(|s| compile_expr(&s.init, 0)).collect(),
                actions: c
                    .actions
                    .iter()
                    .map(|a| compile_stmts(&a.body, a.locals))
                    .collect(),
                view: compile_view(&c.template),
            })
            .collect(),
    }
}

/// Compiles an expression that may use `locals` slots.
pub fn compile_expr(e: &Expr, locals: usize) -> Chunk {
    let mut c = Compiler::new(locals);
    c.expr(e);
    c.finish()
}

/// Compiles a statement list (an action body).
pub fn compile_stmts(stmts: &[Stmt], locals: usize) -> Chunk {
    let mut c = Compiler::new(locals);
    for s in stmts {
        c.stmt(s);
    }
    c.finish()
}

struct Compiler {
    chunk: Chunk,
    next_temp: usize,
}

impl Compiler {
    fn new(locals: usize) -> Self {
        Compiler {
            chunk: Chunk {
                locals,
                ..Chunk::default()
            },
            next_temp: locals,
        }
    }

    fn finish(mut self) -> Chunk {
        self.chunk.locals = self.chunk.locals.max(self.next_temp);
        self.chunk
    }

    fn emit(&mut self, op: Op) -> usize {
        self.chunk.code.push(op);
        self.chunk.code.len() - 1
    }

    fn here(&self) -> u32 {
        self.chunk.code.len() as u32
    }

    fn patch(&mut self, at: usize) {
        let target = self.here();
        match &mut self.chunk.code[at] {
            Op::Jump(t) | Op::JumpIfFalse(t) | Op::JumpIfTrue(t) => *t = target,
            _ => unreachable!("only jumps are patched"),
        }
    }

    fn constant(&mut self, v: Value) {
        let i = self.chunk.consts.len() as u32;
        self.chunk.consts.push(v);
        self.emit(Op::Const(i));
    }

    fn temp(&mut self) -> u32 {
        let t = self.next_temp;
        self.next_temp += 1;
        t as u32
    }

    fn stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::Assign {
                root,
                path,
                op,
                value,
            } => {
                if let Some(op) = op {
                    self.emit(Op::LoadState(*root as u32));
                    for p in path {
                        self.emit(Op::Field(*p as u32));
                    }
                    self.expr(value);
                    self.emit(bin_op(*op));
                } else {
                    self.expr(value);
                }
                let mut full = vec![*root as u32];
                full.extend(path.iter().map(|p| *p as u32));
                let i = self.chunk.paths.len() as u32;
                self.chunk.paths.push(full);
                self.emit(Op::StoreState(i));
            }
            Stmt::Let(slot, e) => {
                self.expr(e);
                self.emit(Op::StoreLocal(*slot as u32));
            }
            Stmt::Emit(event, args) => {
                for a in args {
                    self.expr(a);
                }
                self.emit(Op::Emit {
                    event: *event as u32,
                    argc: args.len() as u32,
                });
            }
            Stmt::If(cond, then, els) => {
                self.expr(cond);
                let to_else = self.emit(Op::JumpIfFalse(0));
                for s in then {
                    self.stmt(s);
                }
                let to_end = self.emit(Op::Jump(0));
                self.patch(to_else);
                for s in els {
                    self.stmt(s);
                }
                self.patch(to_end);
            }
            Stmt::Expr(e) => {
                self.expr(e);
                self.emit(Op::Pop);
            }
            Stmt::Do(e) => {
                self.expr(e);
                self.emit(Op::Do);
            }
            Stmt::Cancel(name) => {
                let i = self.chunk.consts.len() as u32;
                self.chunk.consts.push(Value::Str(name.as_str().into()));
                self.emit(Op::Cancel(i));
            }
        }
    }

    fn expr(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Lit(l) => self.constant(lit_value(l)),
            ExprKind::Local(i) => {
                self.emit(Op::LoadLocal(*i as u32));
            }
            ExprKind::State(i) => {
                self.emit(Op::LoadState(*i as u32));
            }
            ExprKind::Prop(i) => {
                self.emit(Op::LoadProp(*i as u32));
            }
            ExprKind::StateRecord => {
                self.emit(Op::LoadStateRecord);
            }
            ExprKind::PropsRecord => {
                self.emit(Op::LoadPropsRecord);
            }
            ExprKind::Events => {
                self.emit(Op::LoadEvents);
            }
            ExprKind::Field(base, i) => {
                self.expr(base);
                self.emit(Op::Field(*i as u32));
            }
            ExprKind::Unary(op, inner) => {
                self.expr(inner);
                self.emit(match op {
                    UnOp::Neg => Op::Neg,
                    UnOp::Not => Op::Not,
                });
            }
            ExprKind::Binary(BinOp::And, l, r) | ExprKind::Binary(BinOp::Or, l, r) => {
                let is_and = matches!(e.kind, ExprKind::Binary(BinOp::And, ..));
                self.expr(l);
                self.emit(Op::Dup);
                let skip = self.emit(if is_and {
                    Op::JumpIfFalse(0)
                } else {
                    Op::JumpIfTrue(0)
                });
                self.emit(Op::Pop);
                self.expr(r);
                self.patch(skip);
            }
            ExprKind::Binary(op, l, r) => {
                self.expr(l);
                self.expr(r);
                self.emit(bin_op(*op));
            }
            ExprKind::Call(f, args) => {
                for a in args {
                    self.expr(a);
                }
                self.emit(Op::Call {
                    func: *f as u32,
                    argc: args.len() as u32,
                });
            }
            ExprKind::Ctor { variant, args, .. } => {
                for a in args {
                    self.expr(a);
                }
                self.emit(Op::MakeCtor {
                    variant: *variant as u32,
                    len: args.len() as u32,
                });
            }
            ExprKind::List(items) => {
                for i in items {
                    self.expr(i);
                }
                self.emit(Op::MakeList(items.len() as u32));
            }
            ExprKind::Record(fields) => {
                for f in fields {
                    self.expr(f);
                }
                self.emit(Op::MakeRecord(fields.len() as u32));
            }
            ExprKind::Update(base, updates) => {
                self.expr(base);
                for (i, v) in updates {
                    self.expr(v);
                    self.emit(Op::SetField(*i as u32));
                }
            }
            ExprKind::If(c, t, f) => {
                self.expr(c);
                let to_else = self.emit(Op::JumpIfFalse(0));
                self.expr(t);
                let to_end = self.emit(Op::Jump(0));
                self.patch(to_else);
                self.expr(f);
                self.patch(to_end);
            }
            ExprKind::Match(scrutinee, arms) => {
                self.expr(scrutinee);
                let tmp = self.temp();
                self.emit(Op::StoreLocal(tmp));
                let mut ends = Vec::new();
                for arm in arms {
                    self.pattern(&arm.pat, tmp);
                    let mut nexts = vec![self.emit(Op::JumpIfFalse(0))];
                    if let Some(g) = &arm.guard {
                        self.expr(g);
                        nexts.push(self.emit(Op::JumpIfFalse(0)));
                    }
                    self.expr(&arm.body);
                    ends.push(self.emit(Op::Jump(0)));
                    for n in nexts {
                        self.patch(n);
                    }
                }
                self.emit(Op::NoMatch);
                for e in ends {
                    self.patch(e);
                }
            }
            ExprKind::Block(lets, value) => {
                for (slot, v) in lets {
                    self.expr(v);
                    self.emit(Op::StoreLocal(*slot as u32));
                }
                self.expr(value);
            }
            ExprKind::ResultCtor(ok, v) => {
                self.expr(v);
                self.emit(Op::MakeCtor {
                    variant: if *ok { 0 } else { 1 },
                    len: 1,
                });
            }
            ExprKind::Builtin(b, args) => {
                for a in args {
                    self.expr(a);
                }
                self.emit(Op::Builtin(*b));
            }
            ExprKind::Interp(parts) => {
                self.constant(Value::Str("".into()));
                for p in parts {
                    match p {
                        InterpPart::Text(t) => self.constant(Value::Str(t.as_str().into())),
                        InterpPart::Value(v) => {
                            self.expr(v);
                            self.emit(Op::Show);
                        }
                    }
                    self.emit(Op::Add);
                }
            }
            ExprKind::Effect(effect, args) => {
                for a in args {
                    self.expr(a);
                }
                let i = self.chunk.effects.len() as u32;
                self.chunk.effects.push(EffectSpec {
                    module: effect.module.as_str().into(),
                    op: effect.op.as_str().into(),
                    type_args: effect.type_args.iter().map(|t| t.as_str().into()).collect(),
                    argc: args.len() as u32,
                });
                self.emit(Op::MakeEffect(i));
            }
            ExprKind::BindCmd(cmd, binding) => {
                self.expr(cmd);
                let mut target = None;
                if let Some((action, args)) = &binding.target {
                    for a in args {
                        self.expr(a);
                    }
                    target = Some((*action as u32, args.len() as u32));
                }
                let i = self.chunk.binds.len() as u32;
                self.chunk.binds.push(BindSpec {
                    target,
                    pass_result: binding.pass_result,
                    name: binding.name.as_deref().map(Rc::from),
                    policy: binding.policy,
                });
                self.emit(Op::BindCmd(i));
            }
            ExprKind::Commands => {
                self.emit(Op::LoadCommands);
            }
            ExprKind::Pending => {
                self.emit(Op::LoadPending);
            }
            ExprKind::QueryText(q) => {
                if let Some(l) = &q.label {
                    self.expr(l);
                }
                let role = self.chunk.consts.len() as u32;
                self.chunk.consts.push(Value::Str(q.role.as_str().into()));
                self.emit(Op::QueryText {
                    role,
                    labelled: q.label.is_some(),
                });
            }
        }
    }

    /// Emits code that tests the value in local `slot` against a pattern, binding as it
    /// goes, and leaves a `bool` on the stack.
    fn pattern(&mut self, p: &Pattern, slot: u32) {
        match p {
            Pattern::Wildcard => self.constant(Value::Bool(true)),
            Pattern::Bind(s) => {
                self.emit(Op::LoadLocal(slot));
                self.emit(Op::StoreLocal(*s as u32));
                self.constant(Value::Bool(true));
            }
            Pattern::Lit(l) => {
                self.emit(Op::LoadLocal(slot));
                self.constant(lit_value(l));
                self.emit(Op::Eq);
            }
            Pattern::Some(inner) => {
                self.emit(Op::LoadLocal(slot));
                self.constant(Value::None);
                self.emit(Op::Ne);
                let fail = self.emit(Op::JumpIfFalse(0));
                self.pattern(inner, slot);
                let end = self.emit(Op::Jump(0));
                self.patch(fail);
                self.constant(Value::Bool(false));
                self.patch(end);
            }
            Pattern::Ctor { variant, fields } => {
                self.emit(Op::LoadLocal(slot));
                self.emit(Op::TestCtor(*variant as u32));
                if fields.is_empty() {
                    return;
                }
                let mut fails = vec![self.emit(Op::JumpIfFalse(0))];
                for (i, f) in fields.iter().enumerate() {
                    let t = self.temp();
                    self.emit(Op::LoadLocal(slot));
                    self.emit(Op::Payload(i as u32));
                    self.emit(Op::StoreLocal(t));
                    self.pattern(f, t);
                    fails.push(self.emit(Op::JumpIfFalse(0)));
                }
                self.constant(Value::Bool(true));
                let end = self.emit(Op::Jump(0));
                for f in fails {
                    self.patch(f);
                }
                self.constant(Value::Bool(false));
                self.patch(end);
            }
        }
    }
}

fn bin_op(op: BinOp) -> Op {
    match op {
        BinOp::Add => Op::Add,
        BinOp::Sub => Op::Sub,
        BinOp::Mul => Op::Mul,
        BinOp::Div => Op::Div,
        BinOp::Rem => Op::Rem,
        BinOp::Concat => Op::Concat,
        BinOp::Eq => Op::Eq,
        BinOp::Ne => Op::Ne,
        BinOp::Lt => Op::Lt,
        BinOp::Le => Op::Le,
        BinOp::Gt => Op::Gt,
        BinOp::Ge => Op::Ge,
        BinOp::And | BinOp::Or => unreachable!("short-circuit operators compile to jumps"),
    }
}

fn lit_value(l: &Lit) -> Value {
    match l {
        Lit::Unit => Value::Unit,
        Lit::Bool(b) => Value::Bool(*b),
        Lit::Int(i) => Value::Int(*i),
        Lit::Float(f) => Value::Float(*f),
        Lit::Str(s) => Value::Str(s.as_str().into()),
        Lit::Duration(ms) => Value::Duration(*ms),
        Lit::None => Value::None,
    }
}
