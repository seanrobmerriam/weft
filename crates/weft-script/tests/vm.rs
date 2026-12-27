//! The VM runs actions on a draft, commits atomically and traps without side effects.

use weft_script::{Machine, Trap, Value, compile};
use weft_types::check;

fn component(state: &str, actions: &str, script: &str) -> String {
    format!(
        "<weft version=\"1\">\n<script>\n{script}\n</script>\n<component name=\"C\">\n<state>\n{state}\n</state>\n<events> changed(n: int) </events>\n<actions>\n{actions}\n</actions>\n</component>\n</weft>\n"
    )
}

/// Builds the initial state record and runs one action with no arguments.
fn run(src: &str, action: &str, state: Vec<Value>) -> Result<(Value, Vec<Value>), Trap> {
    let module = check(src).unwrap_or_else(|e| panic!("{e}"));
    let program = compile(&module);
    let c = &module.components[0];
    let ai = c.actions.iter().position(|a| a.name == action).unwrap();
    let mut m = Machine::new(&program);
    let commit = m.run_action(0, ai, &Value::record(state), &Value::record(vec![]), vec![])?;
    Ok((commit.state, commit.events))
}

#[test]
fn an_action_commits_its_draft_and_emits_in_order() {
    let src = component(
        "count: int = 0",
        "increment => { count += 1; emit changed(count); emit changed(count * 10) }",
        "",
    );
    let (state, events) = run(&src, "increment", vec![Value::Int(41)]).unwrap();
    assert_eq!(state, Value::record(vec![Value::Int(42)]));
    assert_eq!(
        events,
        vec![
            Value::Ctor(0, vec![Value::Int(42)].into()),
            Value::Ctor(0, vec![Value::Int(420)].into())
        ]
    );
}

#[test]
fn later_statements_read_the_draft() {
    // Fields are sorted by name: count, doubled.
    let src = component(
        "count: int = 0\ndoubled: int = 0",
        "bump => { count += 1; doubled = count * 2 }",
        "",
    );
    let (state, _) = run(&src, "bump", vec![Value::Int(0), Value::Int(0)]).unwrap();
    assert_eq!(state, Value::record(vec![Value::Int(1), Value::Int(2)]));
}

#[test]
fn nested_fields_update_along_their_path() {
    let src = component(
        "pos: { x: int, y: int } = { x: 0, y: 0 }",
        "right => pos.x += 1",
        "",
    );
    let pos = Value::record(vec![Value::Int(3), Value::Int(7)]);
    let (state, _) = run(&src, "right", vec![pos]).unwrap();
    assert_eq!(
        state,
        Value::record(vec![Value::record(vec![Value::Int(4), Value::Int(7)])])
    );
}

#[test]
fn overflow_and_division_by_zero_trap() {
    let src = component(
        "count: int = 0",
        "increment => count += 1\nhalve => count = count / 0",
        "",
    );
    assert_eq!(
        run(&src, "increment", vec![Value::Int(i64::MAX)]),
        Err(Trap::IntegerOverflow)
    );
    assert_eq!(
        run(&src, "halve", vec![Value::Int(1)]),
        Err(Trap::DivisionByZero)
    );
}

#[test]
fn runaway_code_runs_out_of_fuel_or_stack() {
    let src = component(
        "count: int = 0",
        "spin => count = forever(0)",
        "fn forever(n: int): int => forever(n + 1)",
    );
    assert_eq!(
        run(&src, "spin", vec![Value::Int(0)]),
        Err(Trap::StackOverflow)
    );
    let module = check(&src).unwrap();
    let program = compile(&module);
    let mut m = Machine::new(&program).with_fuel(50);
    let result = m.run_action(
        0,
        0,
        &Value::record(vec![Value::Int(0)]),
        &Value::record(vec![]),
        vec![],
    );
    assert_eq!(result, Err(Trap::OutOfFuel));
}

#[test]
fn matches_bind_payloads_and_respect_guards() {
    let script = "type Status = Idle | Failed(string)\nfn code(s: Status, n: int): int => match s {\n Idle => 0,\n Failed(m) if n > 1 => 2,\n Failed(m) => 1,\n}";
    let src = component(
        "a: int = 0\nb: int = 0\nc: int = 0",
        "go => { a = code(Idle, 5); b = code(Failed(\"x\"), 5); c = code(Failed(\"x\"), 0) }",
        script,
    );
    let (state, _) = run(
        &src,
        "go",
        vec![Value::Int(9), Value::Int(9), Value::Int(9)],
    )
    .unwrap();
    assert_eq!(
        state,
        Value::record(vec![Value::Int(0), Value::Int(2), Value::Int(1)])
    );
}

#[test]
fn and_or_short_circuit() {
    let src = component(
        "ok: bool = false",
        "go => ok = false && 1 / 0 == 0 || true",
        "",
    );
    let (state, _) = run(&src, "go", vec![Value::Bool(false)]).unwrap();
    assert_eq!(state, Value::record(vec![Value::Bool(true)]));
}

#[test]
fn records_spread_and_optionals_match() {
    let script = "type Line = { id: string, qty: int }\nfn bump(l: Line): Line => { ...l, qty: l.qty + 1 }\nfn or0(x: int?): int => match x {\n some(v) => v,\n none => 0,\n}";
    let src = component(
        "line: Line = { id: \"a\", qty: 1 }\nn: int = 0",
        "go => { line = bump(line); n = or0(none) + or0(5) }",
        script,
    );
    let line = Value::record(vec![Value::Str("a".into()), Value::Int(1)]);
    let (state, _) = run(&src, "go", vec![line, Value::Int(0)]).unwrap();
    assert_eq!(
        state,
        Value::record(vec![
            Value::record(vec![Value::Str("a".into()), Value::Int(2)]),
            Value::Int(5)
        ])
    );
}

#[test]
fn commands_are_data_recorded_in_order_with_cancels() {
    use weft_script::CmdOp;
    let src = "<weft version=\"1\">\n<component name=\"S\">\n<state> q: string = \"a b\" </state>\n<actions>\n go => { cancel wait; do time.after(250ms) -> done(q) as wait first }\n done(s: string) => q = `${s}!${q.urlEncode()}`\n</actions>\n</component>\n</weft>\n";
    let module = check(src).unwrap_or_else(|e| panic!("{e}"));
    let program = compile(&module);
    let mut m = Machine::new(&program);
    let state = Value::record(vec![Value::Str("a b".into())]);
    let commit = m
        .run_action(0, 0, &state, &Value::record(vec![]), vec![])
        .unwrap();
    assert_eq!(commit.cmd_ops.len(), 2);
    assert_eq!(commit.cmd_ops[0], CmdOp::Cancel("wait".into()));
    let CmdOp::Start(cmd) = &commit.cmd_ops[1] else {
        panic!()
    };
    assert_eq!(cmd.args, vec![Value::Duration(250)]);
    assert_eq!(
        cmd.target.as_ref().unwrap().args,
        vec![Value::Str("a b".into())]
    );
    assert_eq!(cmd.name.as_deref(), Some("wait"));
    let commit = Machine::new(&program)
        .run_action(
            0,
            1,
            &state,
            &Value::record(vec![]),
            vec![Value::Str("x".into())],
        )
        .unwrap();
    assert_eq!(
        commit.state,
        Value::record(vec![Value::Str("x!a%20b".into())])
    );
}
