//! The checker accepts well-typed modules and rejects ill-typed ones with located errors.

use weft_types::{check, hir::Type};

fn module(body: &str) -> String {
    format!("<weft version=\"1\">\n{body}\n</weft>\n")
}

fn counter(template: &str, actions: &str) -> String {
    module(&format!(
        "<component name=\"Counter\">\n<props> initial: int = 0\nlabel: string = \"Count\" </props>\n<state> count: int = initial </state>\n<events> changed(count: int) </events>\n<template>\n{template}\n</template>\n<actions>\n{actions}\n</actions>\n</component>"
    ))
}

const ACTIONS: &str = "increment => { count += 1; emit changed(count) }\ndecrement => count -= 1\nsetTo(n: int) => count = n";
const TEMPLATE: &str = "<section><heading>{label}</heading><output>{count}</output><button on:click=\"increment\">+</button></section>";

/// The error's line, column and message.
fn error(src: &str) -> (usize, usize, String) {
    let e = check(src).expect_err("expected a type error");
    (e.line, e.column, e.message)
}

fn assert_error(src: &str, needle: &str) -> (usize, usize) {
    let (l, c, msg) = error(src);
    assert!(msg.contains(needle), "{msg:?} should mention {needle:?}");
    (l, c)
}

#[test]
fn the_counter_from_the_standard_checks() {
    let src = include_str!("../../weft-syntax/tests/examples/24-counter.weft");
    let m = check(src).unwrap();
    let c = &m.components[0];
    assert_eq!(c.name, "Counter");
    let props: Vec<_> = c.props.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(props, ["initial", "label"]);
    assert_eq!(c.state[0].ty, Type::Int);
    let actions: Vec<_> = c.actions.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(actions, ["increment", "decrement"]);
    assert_eq!(m.unions[c.event_union].variants[0].name, "changed");
}

#[test]
fn a_message_typo_is_a_compile_error_located_inside_the_attribute() {
    let src = counter("<button on:click=\"incremnt\">+</button>", ACTIONS);
    let (line, col) = assert_error(
        &src,
        "`incremnt` is not a message of `Counter`; its messages are `increment`, `decrement`, `setTo`",
    );
    assert_eq!(line, 8);
    assert_eq!(col, 19);
}

#[test]
fn message_payloads_are_checked() {
    let src = counter("<button on:click=\"setTo(true)\">+</button>", ACTIONS);
    assert_error(&src, "expected `int`, found `bool`");
    let src = counter("<button on:click=\"setTo\">+</button>", ACTIONS);
    assert_error(&src, "the message `setTo` takes 1 value, but 0 were given");
}

#[test]
fn event_payloads_are_open_until_the_element_registry() {
    let src = counter(
        "<input label=\"n\" on:input=\"setTo(event.value)\" />",
        ACTIONS,
    );
    check(&src).unwrap();
}

#[test]
fn props_are_read_only() {
    let src = counter(TEMPLATE, "increment => initial += 1");
    assert_error(&src, "`initial` is a prop; props are read-only");
}

#[test]
fn numbers_never_convert_silently() {
    let src = counter(TEMPLATE, "increment => count = count + 1.5");
    assert_error(&src, "`+` can't combine `int` and `float`");
    let src = module("<script>\n fn f(): string => \"1\" + 1\n</script>");
    assert_error(&src, "`+` can't combine `string` and `int`");
}

#[test]
fn unknown_names_and_events_are_errors() {
    let src = counter("<output>{cout}</output>", ACTIONS);
    assert_error(&src, "unknown name `cout`");
    let src = counter(TEMPLATE, "increment => emit chnged(count)");
    assert_error(&src, "`chnged` is not an event of `Counter`");
    let src = counter(TEMPLATE, "increment => emit changed(\"x\")");
    assert_error(&src, "expected `int`, found `string`");
}

#[test]
fn state_initializers_read_props_but_not_state() {
    let src = module(
        "<component name=\"C\">\n<props> a: int = 1 </props>\n<state> b: int = a\nc: int = b </state>\n</component>",
    );
    assert_error(&src, "state initializers can't read state");
}

#[test]
fn unions_and_matches_are_checked_for_exhaustiveness() {
    let ok = module(
        "<script>\n type Status = Idle | Loading | Failed(string)\n fn label(s: Status): string => match s {\n  Idle => \"Ready\",\n  Loading => \"Loading\",\n  Failed(m) => m,\n }\n</script>",
    );
    check(&ok).unwrap();
    let missing = module(
        "<script>\n type Status = Idle | Loading | Failed(string)\n fn label(s: Status): string => match s {\n  Idle => \"Ready\",\n }\n</script>",
    );
    assert_error(&missing, "missing `Loading`, `Failed`");
    let wrong = module(
        "<script>\n type Status = Idle | Failed(string)\n fn label(s: Status): string => match s {\n  Failed(m, n) => m,\n  _ => \"\",\n }\n</script>",
    );
    assert_error(&wrong, "`Failed` holds 1 value(s), but the pattern has 2");
}

#[test]
fn records_and_optionals() {
    let src = module(
        "<script>\n type Line = { id: string, qty: int }\n fn bump(l: Line): Line => { ...l, qty: l.qty + 1 }\n fn first(xs: int?): int => match xs {\n  some(x) => x,\n  none => 0,\n }\n</script>",
    );
    check(&src).unwrap();
    let bad = module(
        "<script>\n type Line = { id: string, qty: int }\n fn f(l: Line): int => l.price\n</script>",
    );
    assert_error(&bad, "has no field `price`");
}

#[test]
fn later_features_are_reported_not_misread() {
    let src = counter(TEMPLATE, "increment => do random.uuid() -> setTo");
    assert_error(&src, "the command `random.uuid` is not supported yet");
    let src = module("<component name=\"C\">\n<derived> d: int = 1 </derived>\n</component>");
    assert_error(&src, "`<derived>` is not supported yet");
}

#[test]
fn tests_must_name_a_component() {
    let src = module("<tests for=\"Nope\">\n test \"t\" { expect true }\n</tests>");
    assert_error(&src, "names no component");
}

#[test]
fn test_steps_are_type_checked() {
    let src = counter(TEMPLATE, ACTIONS).replace(
            "</weft>",
            "<tests for=\"Counter\">\n test \"t\" {\n  given state { count: \"x\" }\n }\n</tests>\n</weft>"
        );
    assert_error(&src, "expected `int`, found `string`");
    let src = counter(TEMPLATE, ACTIONS).replace(
        "</weft>",
        "<tests for=\"Counter\">\n test \"t\" {\n  send reset\n }\n</tests>\n</weft>",
    );
    assert_error(&src, "`reset` is not a message of `Counter`");
}

fn search(actions: &str) -> String {
    module(&format!(
        "<script>\n type Hit = {{ name: string }}\n</script>\n<component name=\"S\">\n<state> q: string = \"\"\nn: int = 0 </state>\n<actions>\n{actions}\n</actions>\n</component>"
    ))
}

#[test]
fn commands_send_their_result_to_a_matching_message() {
    let ok = search(
        "go => do http.get<Hit[]>(`/a?q=${q.urlEncode()}`) -> got as fetch\ngot(r: Result<Hit[], HttpError>) => n = match r {\n ok(hs) => hs.length(),\n err(e) => e.status,\n}\nwait => do time.after(250ms) -> tick(1) as timer first\ntick(k: int) => n += k\nstop => { cancel fetch; cancel timer }",
    );
    let m = check(&ok).unwrap();
    let names: Vec<_> = m.components[0]
        .commands
        .iter()
        .map(|(n, _)| n.as_str())
        .collect();
    assert_eq!(names, ["fetch", "timer"]);
    assert_eq!(m.components[0].commands[1].1, Type::Unit);
}

#[test]
fn a_result_needs_somewhere_to_go() {
    assert_error(
        &search("go => do http.get<Hit[]>(\"/a\")"),
        "send the result to a message with `-> message`",
    );
    assert_error(
        &search("go => do http.get<Hit[]>(\"/a\") -> tick\ntick(k: int) => n += k"),
        "`tick` receives `int` last, but this command yields `Result<",
    );
    assert_error(
        &search("go => do time.after(\"soon\")"),
        "expected `duration`, found `string`",
    );
}

#[test]
fn cancel_names_a_command() {
    assert_error(
        &search("go => cancel lookup"),
        "no command is named `lookup`",
    );
}

#[test]
fn interpolation_and_methods_are_typed() {
    assert_error(
        &search("go => q = `n is ${[1]}`"),
        "only text, numbers, booleans and durations can go inside",
    );
    assert_error(
        &search("go => n = q.size()"),
        "the method `size` on `string` is not supported yet",
    );
    check(&search("go => q = `${n} items, ${q.trim()}`")).unwrap();
}

#[test]
fn results_must_match_both_cases() {
    let src = search("got(r: Result<int, string>) => n = match r {\n ok(v) => v,\n}");
    assert_error(&src, "missing `err(_)`");
}

// ----- Templates (slice 4) -----

#[test]
fn the_template_becomes_a_typed_view() {
    use weft_types::hir::ViewNode;
    let src = include_str!("../../weft-syntax/tests/examples/24-counter.weft");
    let m = check(src).unwrap();
    let view = &m.components[0].template;
    let Some(ViewNode::Element(section)) = view.iter().find(|n| matches!(n, ViewNode::Element(_)))
    else {
        panic!("expected the section, got {view:?}");
    };
    assert_eq!(section.tag, "section");
    let tags: Vec<_> = section
        .children
        .iter()
        .filter_map(|n| match n {
            ViewNode::Element(e) => Some(e.tag.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(tags, ["heading", "output", "button", "button"]);
    let Some(ViewNode::Element(heading)) = section
        .children
        .iter()
        .find(|n| matches!(n, ViewNode::Element(_)))
    else {
        panic!()
    };
    assert!(matches!(&heading.children[..], [ViewNode::Value(e)] if e.ty == Type::String));
}

#[test]
fn if_tests_are_bools() {
    assert_error(
        &counter("<if test={count}><p>Some</p></if>", ACTIONS),
        "expected `bool`, found `int`",
    );
    check(&counter(
        "<if test={count > 0}><p>Some</p><elif test={count < 0} /><p>Less</p><else /><p>None</p></if>",
        ACTIONS,
    ))
    .unwrap();
}

#[test]
fn class_directives_are_bools() {
    assert_error(
        &counter("<p class:big={label}>Hi</p>", ACTIONS),
        "expected `bool`, found `string`",
    );
}

#[test]
fn later_template_features_are_kept_as_markers() {
    use weft_types::hir::ViewNode;
    let m = check(&counter(
        "<section><each item in={[1, 2]}><p>{item}</p></each></section>",
        ACTIONS,
    ))
    .unwrap();
    let Some(ViewNode::Element(section)) = m.components[0]
        .template
        .iter()
        .find(|n| matches!(n, ViewNode::Element(_)))
    else {
        panic!()
    };
    assert!(matches!(&section.children[0], ViewNode::Later { what, .. } if what == "each"));
}

// ----- Render tests (slice 5) -----

fn with_tests(tests: &str) -> String {
    let src = include_str!("../../weft-syntax/tests/examples/24-counter.weft");
    src.replace(
        "</weft>",
        &format!("  <tests for=\"Counter\">\n{tests}\n  </tests>\n</weft>"),
    )
}

#[test]
fn render_names_the_component_under_test_and_its_props() {
    check(&with_tests(
        "test \"t\" {\n render Counter(label: \"Votes\", initial: 2)\n expect heading().text == \"Votes\"\n click button(\"Increase\")\n }",
    ))
    .unwrap();
    assert_error(
        &with_tests("test \"t\" {\n render Other()\n }"),
        "this test is for `Counter`",
    );
    assert_error(
        &with_tests("test \"t\" {\n render Counter(\"Votes\")\n }"),
        "name each prop",
    );
    assert_error(
        &with_tests("test \"t\" {\n render Counter(colour: 1)\n }"),
        "`Counter` has no prop `colour`",
    );
    assert_error(
        &with_tests("test \"t\" {\n render Counter(initial: \"two\")\n }"),
        "expected `int`, found `string`",
    );
}

#[test]
fn queries_have_text() {
    assert_error(
        &with_tests("test \"t\" {\n expect heading().size == 2\n }"),
        "a query like `heading()` has `.text`",
    );
    assert_error(
        &with_tests("test \"t\" {\n click 3\n }"),
        "`click` takes a query, like `button(\"Save\")`",
    );
}
