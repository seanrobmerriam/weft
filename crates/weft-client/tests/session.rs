//! The client's session, without a window: frames, hit testing and clicks.

use std::time::{Duration, Instant};

use weft_client::{App, ClientHost, Session};

const COUNTER: &str = include_str!("../../weft-test/tests/modules/counter.weft");
const PANEL: &str = include_str!("../../weft-test/tests/modules/panel.weft");

fn output(snapshot: &str) -> String {
    let mut lines = snapshot.lines();
    while let Some(l) = lines.next() {
        if l.trim_start().starts_with("output ") {
            return lines.next().unwrap().trim().to_string();
        }
    }
    panic!("no output in {snapshot}")
}

#[test]
fn a_frame_matches_the_layout_snapshot() {
    let app = App::load(COUNTER, None).unwrap();
    let s = Session::new(&app, ClientHost::default()).unwrap();
    let frame = s.frame(320.0).unwrap();
    let snap = frame.snapshot();
    assert!(snap.starts_with("Counter 0,0 320x202.4\n"), "{snap}");
    assert!(snap.contains("button 0,170 90x32.4"), "{snap}");
}

#[test]
fn clicking_a_button_runs_its_action() {
    let app = App::load(COUNTER, None).unwrap();
    let mut s = Session::new(&app, ClientHost::default()).unwrap();
    let frame = s.frame(320.0).unwrap();
    // The middle of "Increase".
    assert!(s.click(&frame, 40.0, 186.0).unwrap());
    let frame = s.frame(320.0).unwrap();
    assert_eq!(output(&frame.snapshot()), "line 0,60.8 16x44.8 \"1\"");
    // "Decrease", twice.
    assert!(s.click(&frame, 5.0, 125.0).unwrap());
    assert!(s.click(&frame, 5.0, 125.0).unwrap());
    let frame = s.frame(320.0).unwrap();
    assert_eq!(output(&frame.snapshot()), "line 0,60.8 32x44.8 \"-1\"");
}

#[test]
fn a_click_on_a_buttons_text_reaches_the_button() {
    let app = App::load(COUNTER, None).unwrap();
    let mut s = Session::new(&app, ClientHost::default()).unwrap();
    let frame = s.frame(320.0).unwrap();
    // Inside the "Increase" line box, which has no node of its own.
    assert!(s.click(&frame, 20.0, 180.0).unwrap());
    assert_eq!(
        output(&s.frame(320.0).unwrap().snapshot()),
        "line 0,60.8 16x44.8 \"1\""
    );
}

#[test]
fn clicks_that_miss_change_nothing() {
    let app = App::load(COUNTER, None).unwrap();
    let mut s = Session::new(&app, ClientHost::default()).unwrap();
    let frame = s.frame(320.0).unwrap();
    // Beside the buttons, on the heading, and outside the window.
    assert!(!s.click(&frame, 200.0, 186.0).unwrap());
    assert!(!s.click(&frame, 10.0, 10.0).unwrap());
    assert!(!s.click(&frame, 10.0, 900.0).unwrap());
    assert_eq!(
        output(&s.frame(320.0).unwrap().snapshot()),
        "line 0,60.8 16x44.8 \"0\""
    );
}

#[test]
fn handler_arguments_are_evaluated() {
    let app = App::load(PANEL, None).unwrap();
    let mut s = Session::new(&app, ClientHost::default()).unwrap();
    let frame = s.frame(400.0).unwrap();
    let add = frame.find("button", "Add two").expect("an Add two button");
    assert!(s.click(&frame, add.0 + 1.0, add.1 + 1.0).unwrap());
    assert_eq!(s.state_field("clicks").as_deref(), Some("2"));
    // A button with no on:click does nothing.
    let close = frame.find("button", "Close").expect("a Close button");
    assert!(!s.click(&frame, close.0 + 1.0, close.1 + 1.0).unwrap());
}

#[test]
fn frames_paint_at_the_window_scale() {
    let app = App::load(COUNTER, None).unwrap();
    let s = Session::new(&app, ClientHost::default()).unwrap();
    let one = s.frame(320.0).unwrap().paint(320, 240, 1.0);
    let two = s.frame(320.0).unwrap().paint(640, 480, 2.0);
    assert_eq!((one.width, one.height), (320, 240));
    assert_eq!((two.width, two.height), (640, 480));
    // A button border pixel at 1x is at twice the position at 2x.
    assert_eq!(one.pixel(0, 130), two.pixel(0, 260));
    assert_eq!(one.pixel(300, 10), two.pixel(600, 20));
}

#[test]
fn the_document_of_a_module_loads_without_a_component() {
    let src = "<weft version=\"1\">\n<document>\n<body>\n<heading>Hi</heading>\n</body>\n</document>\n</weft>\n";
    let app = App::load(src, None).unwrap();
    let mut s = Session::new(&app, ClientHost::default()).unwrap();
    let frame = s.frame(200.0).unwrap();
    assert!(frame.snapshot().contains("\"Hi\""), "{}", frame.snapshot());
    assert!(!s.click(&frame, 1.0, 1.0).unwrap());
}

#[test]
fn the_client_host_runs_timers_on_the_real_clock() {
    use weft_runtime::{CmdHandle, Host};
    use weft_script::{CmdValue, Value};
    use weft_types::hir::Policy;
    let make = |module: &str, op: &str, args| CmdValue {
        module: module.into(),
        op: op.into(),
        type_args: vec![],
        args,
        target: None,
        pass_result: false,
        name: None,
        policy: Policy::default(),
    };
    let mut host = ClientHost::default();
    let cmd = make("time", "after", vec![Value::Duration(50)]);
    let start = Instant::now();
    host.start(CmdHandle(1), &cmd);
    host.start(CmdHandle(2), &make("http", "get", vec![]));
    assert_eq!(host.unsupported(), &["http.get".to_string()]);
    let deadline = host.next_deadline().unwrap();
    assert!(deadline >= start + Duration::from_millis(50));
    assert!(host.due(start).is_empty());
    assert_eq!(host.due(deadline), vec![CmdHandle(1)]);
    assert!(host.next_deadline().is_none());
    host.start(CmdHandle(3), &cmd);
    host.cancel(CmdHandle(3));
    assert!(host.next_deadline().is_none());
}
