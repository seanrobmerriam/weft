//! Slice 2's goal: the Counter's action tests from the standard pass headless.

use weft_test::{Outcome, run_module};

fn run(src: &str) -> Vec<(String, Outcome)> {
    let report = run_module(src).unwrap_or_else(|e| panic!("{e}"));
    report
        .results
        .into_iter()
        .map(|r| (r.name, r.outcome))
        .collect()
}

#[test]
fn the_counters_action_tests_pass_and_its_render_test_waits_for_the_renderer() {
    let src = include_str!("modules/counter.weft");
    let results = run(src);
    assert_eq!(results.len(), 3);
    assert_eq!(results[0], ("increment adds one".into(), Outcome::Passed));
    assert!(
        matches!(&results[1], (name, Outcome::Skipped(why)) if name == "renders the label and the count" && why.contains("renderer")),
        "{:?}",
        results[1]
    );
    assert_eq!(
        results[2],
        (
            "increment then decrement returns to the start".into(),
            Outcome::Passed
        )
    );
}

const COUNTER: &str = r#"
  <component name="Counter">
    <props> initial: int = 0 </props>
    <state> count: int = initial </state>
    <events> changed(count: int) </events>
    <template><output>{count}</output></template>
    <actions>
      increment => { count += 1; emit changed(count) }
      reset => count = 0
    </actions>
  </component>
"#;

fn with_tests(tests: &str) -> String {
    format!("<weft version=\"1\">{COUNTER}<tests for=\"Counter\">\n{tests}\n</tests>\n</weft>\n")
}

#[test]
fn a_failed_expectation_names_the_expression() {
    let results = run(&with_tests(
        "test \"t\" { given props { initial: 1 }\n send increment\n expect state.count == 5 }",
    ));
    match &results[0].1 {
        Outcome::Failed(msg) => assert!(msg.contains("state.count == 5"), "{msg}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn state_initializes_from_props_once() {
    let results = run(&with_tests(
        "test \"t\" { given props { initial: 7 }\n expect state.count == 7\n send reset\n expect state.count == 0 }",
    ));
    assert_eq!(results[0].1, Outcome::Passed);
}

#[test]
fn properties_report_the_smallest_counterexample() {
    let results = run(&with_tests(
        "property \"p\" {\n forall n: int in -1000..1000\n given state { count: n }\n send increment\n expect state.count < 500\n}",
    ));
    match &results[0].1 {
        Outcome::Failed(msg) => assert!(msg.contains("n = 499"), "{msg}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_overflowing_action_traps_and_rolls_back() {
    let results = run(&with_tests(
        "test \"t\" { given state { count: 9223372036854775807 }\n send increment\n expect state.count == 0 }",
    ));
    match &results[0].1 {
        Outcome::Failed(msg) => assert!(msg.contains("integer overflow"), "{msg}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn emitted_events_are_visible_to_tests() {
    let results = run(&with_tests(
        "test \"t\" { send increment\n send increment\n expect events == [changed(2)] }",
    ));
    assert_eq!(results[0].1, Outcome::Passed);
}
