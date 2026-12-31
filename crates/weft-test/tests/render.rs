//! Render tests run headless: `render`, role queries and `click`.

use weft_test::{Outcome, run_module};

fn outcomes(src: &str) -> Vec<(String, Outcome)> {
    run_module(src)
        .unwrap_or_else(|e| panic!("{e}"))
        .results
        .into_iter()
        .map(|r| (r.name, r.outcome))
        .collect()
}

fn outcome(list: &[(String, Outcome)], name: &str) -> Outcome {
    list.iter()
        .find(|(n, _)| n == name)
        .unwrap_or_else(|| panic!("no test named {name:?}"))
        .1
        .clone()
}

#[test]
fn the_counters_render_test_from_the_standard_passes() {
    let list = outcomes(include_str!("modules/counter.weft"));
    assert_eq!(
        outcome(&list, "renders the label and the count"),
        Outcome::Passed
    );
    assert!(list.iter().all(|(_, o)| *o == Outcome::Passed), "{list:?}");
}

const PANEL: &str = include_str!("modules/panel.weft");

#[test]
fn clicks_dispatch_the_handlers_message() {
    let list = outcomes(PANEL);
    for name in [
        "click reveals the details",
        "a click passes the handler's arguments",
        "a query finds a control by its label",
        "queries mount the component when no render came first",
    ] {
        assert_eq!(outcome(&list, name), Outcome::Passed, "{name}");
    }
}

#[test]
fn failed_queries_say_what_is_on_screen() {
    let list = outcomes(PANEL);
    let failed = |name: &str| match outcome(&list, name) {
        Outcome::Failed(m) => m,
        other => panic!("{name}: expected a failure, got {other:?}"),
    };
    let m = failed("a missing element fails");
    assert!(m.contains("no `p` is on screen"), "{m}");
    let m = failed("an ambiguous query fails");
    assert!(
        m.contains("3 `button` elements are on screen; give a label, like `button(\"Open\")`"),
        "{m}"
    );
    let m = failed("a button without a handler fails");
    assert!(m.contains("`button(\"Close\")` has no `on:click`"), "{m}");
}

#[test]
fn key_presses_are_skipped_until_focus_exists() {
    let list = outcomes(PANEL);
    match outcome(&list, "keys wait for focus") {
        Outcome::Skipped(why) => assert!(why.contains("focus"), "{why}"),
        other => panic!("expected a skip, got {other:?}"),
    }
}
