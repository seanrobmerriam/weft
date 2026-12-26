//! Slice 3's goal: the AccountSearch effects test from the standard passes on the runtime,
//! with commands resolved by the test host instead of mocks.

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
fn only_the_settled_query_reaches_the_network() {
    let results = run(include_str!("modules/account-search.weft"));
    assert_eq!(
        results,
        vec![(
            "only the settled query reaches the network".into(),
            Outcome::Passed
        )]
    );
}

const SEARCH: &str = r#"
  <script>
    type Hit = { name: string }
    type SearchState = Idle | Loading | Loaded(Hit[]) | Failed(string)
  </script>
  <component name="Search">
    <state>
      query: string = ""
      results: SearchState = Idle
      ticks: int = 0
    </state>
    <actions>
      typed(q: string) => {
        query = q
        if q.isEmpty() { results = Idle; cancel wait; cancel lookup }
        else { do time.after(250ms) -> settled(q) as wait }
      }
      settled(q: string) => {
        results = Loading
        do http.get<Hit[]>(`/api?q=${q.urlEncode()}`) -> found as lookup
      }
      found(r: Result<Hit[], HttpError>) => results = match r {
        ok(hits) => Loaded(hits),
        err(e) => Failed(e.message),
      }
      poll => do time.after(1s) -> tick as poller first
      tick => ticks += 1
      fetchBoth => {
        do http.get<Hit[]>("/a") -> found as page queue
        do http.get<Hit[]>("/b") -> found as page queue
      }
    </actions>
  </component>
"#;

fn with_test(body: &str) -> String {
    format!(
        "<weft version=\"1\">{SEARCH}<tests for=\"Search\">\ntest \"t\" {{\n{body}\n}}\n</tests>\n</weft>\n"
    )
}

fn outcome(body: &str) -> Outcome {
    run(&with_test(body)).remove(0).1
}

#[test]
fn a_newer_command_with_the_same_name_cancels_the_running_one() {
    assert_eq!(
        outcome(
            "send typed(\"a\")\nsend typed(\"ab\")\nexpect pending == [time.after(250ms) -> settled(\"ab\") as wait]"
        ),
        Outcome::Passed
    );
}

#[test]
fn cancel_stops_a_running_command() {
    assert_eq!(
        outcome(
            "send typed(\"a\")\nsend typed(\"\")\nexpect pending == []\nexpect state.results == Idle"
        ),
        Outcome::Passed
    );
}

#[test]
fn the_virtual_clock_fires_timers() {
    assert_eq!(
        outcome(
            "send typed(\"acme\")\nadvance 249ms\nexpect state.results == Idle\nadvance 1ms\nexpect state.results == Loading"
        ),
        Outcome::Passed
    );
}

#[test]
fn first_ignores_a_repeat_while_one_runs() {
    assert_eq!(
        outcome(
            "send poll\nsend poll\nexpect pending == [time.after(1s) -> tick as poller first]\nadvance 1s\nexpect state.ticks == 1\nexpect pending == []"
        ),
        Outcome::Passed
    );
}

#[test]
fn queue_starts_the_next_command_when_one_finishes() {
    assert_eq!(
        outcome(
            "send fetchBoth\nexpect pending == [http.get<Hit[]>(\"/a\") -> found as page queue]\nresolve page with err({ message: \"down\", status: 503 })\nexpect state.results == Failed(\"down\")\nexpect pending == [http.get<Hit[]>(\"/b\") -> found as page queue]"
        ),
        Outcome::Passed
    );
}

#[test]
fn resolving_a_command_that_is_not_running_fails_the_test() {
    match outcome("resolve lookup with ok([])") {
        Outcome::Failed(msg) => assert!(
            msg.contains("no running command is named `lookup`"),
            "{msg}"
        ),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_wrong_expectation_shows_what_was_pending() {
    match outcome("send typed(\"a\")\nexpect pending == []") {
        Outcome::Failed(msg) => {
            assert!(msg.contains("expected `pending == []`"), "{msg}");
            assert!(
                msg.contains("time.after(250ms) -> settled(\"a\") as wait"),
                "{msg}"
            );
        }
        other => panic!("{other:?}"),
    }
}
