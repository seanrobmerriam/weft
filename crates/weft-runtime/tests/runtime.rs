//! The runtime runs one message at a time, applies command policies and hands effects
//! to its host. These tests use a host that only records what it was asked to do.

use weft_runtime::{CmdHandle, Envelope, Host, Runtime};
use weft_script::{CmdValue, Value, compile};
use weft_types::check;

#[derive(Default)]
struct Recorder {
    started: Vec<(CmdHandle, String)>,
    cancelled: Vec<CmdHandle>,
}

impl Host for Recorder {
    fn start(&mut self, handle: CmdHandle, cmd: &CmdValue) {
        self.started
            .push((handle, format!("{}.{}", cmd.module, cmd.op)));
    }
    fn cancel(&mut self, handle: CmdHandle) {
        self.cancelled.push(handle);
    }
}

const SRC: &str = r#"<weft version="1">
<component name="C">
  <state> n: int = 0 </state>
  <actions>
    wait => do time.after(1s) -> tick(1) as timer
    once => do time.after(1s) -> tick(10) as single first
    later => do time.after(1s) -> tick(100) as line queue
    stop => cancel timer
    tick(k: int) => n += k
    boom => n = n / 0
  </actions>
</component>
</weft>
"#;

fn action(name: &str) -> u32 {
    let m = check(SRC).unwrap();
    m.components[0]
        .actions
        .iter()
        .position(|a| a.name == name)
        .unwrap() as u32
}

fn send(rt: &mut Runtime<'_, Recorder>, id: usize, name: &str) {
    rt.dispatch(Envelope {
        instance: id,
        action: action(name),
        args: vec![],
    });
    rt.drain().unwrap();
}

#[test]
fn messages_run_in_order_and_commands_reach_the_host() {
    let module = check(SRC).unwrap();
    let program = compile(&module);
    let mut rt = Runtime::new(&program, Recorder::default());
    let id = rt.mount(0, Value::record(vec![])).unwrap();
    send(&mut rt, id, "wait");
    assert_eq!(rt.host.started.len(), 1);
    assert_eq!(rt.pending(id).len(), 1);
    let handle = rt.host.started[0].0;
    assert!(rt.complete(handle, Value::Unit));
    rt.drain().unwrap();
    assert_eq!(rt.state(id), &Value::record(vec![Value::Int(1)]));
    assert!(rt.pending(id).is_empty());
}

#[test]
fn latest_cancels_the_running_command_and_drops_its_late_result() {
    let module = check(SRC).unwrap();
    let program = compile(&module);
    let mut rt = Runtime::new(&program, Recorder::default());
    let id = rt.mount(0, Value::record(vec![])).unwrap();
    send(&mut rt, id, "wait");
    send(&mut rt, id, "wait");
    let (first, second) = (rt.host.started[0].0, rt.host.started[1].0);
    assert_eq!(rt.host.cancelled, vec![first]);
    assert!(
        !rt.complete(first, Value::Unit),
        "a cancelled command's result is dropped"
    );
    assert!(rt.complete(second, Value::Unit));
    rt.drain().unwrap();
    assert_eq!(rt.state(id), &Value::record(vec![Value::Int(1)]));
}

#[test]
fn first_ignores_and_queue_waits() {
    let module = check(SRC).unwrap();
    let program = compile(&module);
    let mut rt = Runtime::new(&program, Recorder::default());
    let id = rt.mount(0, Value::record(vec![])).unwrap();
    send(&mut rt, id, "once");
    send(&mut rt, id, "once");
    assert_eq!(rt.host.started.len(), 1, "first ignores a repeat");
    send(&mut rt, id, "later");
    send(&mut rt, id, "later");
    assert_eq!(
        rt.host.started.len(),
        2,
        "queue holds the second until the first finishes"
    );
    let line = rt.host.started[1].0;
    rt.complete(line, Value::Unit);
    rt.drain().unwrap();
    assert_eq!(rt.host.started.len(), 3);
}

#[test]
fn cancel_stops_a_named_command() {
    let module = check(SRC).unwrap();
    let program = compile(&module);
    let mut rt = Runtime::new(&program, Recorder::default());
    let id = rt.mount(0, Value::record(vec![])).unwrap();
    send(&mut rt, id, "wait");
    send(&mut rt, id, "stop");
    assert_eq!(rt.host.cancelled.len(), 1);
    assert!(rt.pending(id).is_empty());
}

#[test]
fn a_trap_rolls_back_and_reports_a_fault() {
    let module = check(SRC).unwrap();
    let program = compile(&module);
    let mut rt = Runtime::new(&program, Recorder::default());
    let id = rt.mount(0, Value::record(vec![])).unwrap();
    rt.dispatch(Envelope {
        instance: id,
        action: action("boom"),
        args: vec![],
    });
    let fault = rt.drain().unwrap_err();
    assert_eq!(fault.trap, weft_script::Trap::DivisionByZero);
    assert_eq!(rt.state(id), &Value::record(vec![Value::Int(0)]));
}
