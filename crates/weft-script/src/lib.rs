//! The Weft Script bytecode compiler and VM.
//!
//! [`compile`] lowers a checked [`weft_types::hir::Module`] to bytecode; a [`Machine`]
//! runs it under a fuel budget. Actions run on a copy-on-write draft of the component's
//! state: on success the draft becomes the new state, and on a trap (integer overflow,
//! running out of fuel) it is thrown away and nothing changes. Wasm output comes later.

mod compile;
mod value;
mod vm;

pub use compile::{
    BindSpec, CAttr, CView, Chunk, CompiledComponent, EffectSpec, Op, Program, compile,
    compile_expr, compile_stmts,
};
pub use value::{CmdValue, MsgValue, Value, show_duration};
pub use vm::{CmdOp, Commit, DEFAULT_FUEL, Env, Machine, ScreenItem, Trap, find_on_screen};
