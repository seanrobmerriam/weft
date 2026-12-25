//! Structure of the syntax tree for the constructs the standard defines.

mod common;

use common::{count, first_text, in_component, in_template};
use weft_syntax::SyntaxKind::*;

#[test]
fn raw_blocks_get_their_sublanguage() {
    let src = in_component(
        "<props> initial: int = 0, label: string = \"Count\" </props>\n\
         <state> count: int = initial </state>\n\
         <events> changed(count: int) </events>\n\
         <actions>\n  increment => count += 1\n  decrement => count -= 1\n</actions>",
    );
    assert_eq!(count(&src, FIELD_LIST), 2);
    assert_eq!(count(&src, FIELD), 3);
    assert_eq!(count(&src, EVENT_DECL), 1);
    assert_eq!(count(&src, ACTION), 2);
    assert_eq!(count(&src, ASSIGN_STMT), 2);
}

#[test]
fn single_statement_bodies_end_at_the_next_action() {
    let src = in_component(
        "<actions>\n up => emit changed(value + step)\n down => emit changed(value - step)\n</actions>",
    );
    assert_eq!(count(&src, ACTION), 2);
    assert_eq!(count(&src, EMIT_STMT), 2);
}

#[test]
fn statements_read_the_draft_in_order() {
    let src = in_component("<actions> bump => { count += 1; doubled = count * 2 } </actions>");
    assert_eq!(count(&src, ASSIGN_STMT), 2);
    assert_eq!(count(&src, BIN_EXPR), 1);
}

#[test]
fn a_paren_on_a_new_line_starts_a_new_statement() {
    let src = in_component("<actions>\n a => {\n  x = y\n  (z)\n }\n</actions>");
    assert_eq!(count(&src, ASSIGN_STMT), 1);
    assert_eq!(count(&src, EXPR_STMT), 1);
    assert_eq!(count(&src, CALL_EXPR), 0);
}

#[test]
fn commands_take_a_target_message_a_name_and_a_policy() {
    let src = in_component(
        "<actions> settled(q: string) => do http.get<Hit[]>(`/api?q=${q}`) -> found as lookup first </actions>",
    );
    assert_eq!(count(&src, DO_STMT), 1);
    assert_eq!(count(&src, GENERIC_EXPR), 1);
    assert_eq!(count(&src, ARRAY_TYPE), 1);
    assert_eq!(count(&src, CMD_EXPR), 1);
    assert_eq!(first_text(&src, CMD_NAME), "as lookup first");
}

#[test]
fn less_than_without_a_call_is_a_comparison() {
    let src = in_component("<derived> small: bool = a < b && c > d </derived>");
    assert_eq!(count(&src, GENERIC_EXPR), 0);
    assert_eq!(count(&src, BIN_EXPR), 3);
}

#[test]
fn templates_interpolate_and_dispatch() {
    let src = in_template(
        "<section>\n<heading>{label}</heading>\n<button on:click=\"increment\">Increase</button>\n</section>",
    );
    assert_eq!(count(&src, INTERP), 1);
    assert_eq!(count(&src, ATTR), 3); // version, name and on:click
}

#[test]
fn case_takes_a_pattern() {
    let src = in_template(
        "<match on={s}>\n<case Idle />\n<case Failed(reason)>Could not load: {reason}</case>\n</match>",
    );
    assert_eq!(count(&src, CASE_PATTERN), 2);
    assert_eq!(count(&src, CTOR_PAT), 2);
    assert_eq!(count(&src, BIND_PAT), 1);
}

#[test]
fn elements_can_appear_inside_expressions() {
    let src = in_template("<defer fallback={<Spinner />}>\n<History account={id} />\n</defer>");
    assert_eq!(count(&src, ELEMENT), 6); // weft, component, template, defer, Spinner, History
}

#[test]
fn directives_keep_their_modifiers() {
    let src = in_template(
        "<input label=\"Q\" on:input.debounce(300ms)=\"typed(event.value)\" on:keydown.mod+s=\"save\" />",
    );
    assert_eq!(count(&src, ATTR), 5); // version, name, label and two directives
}

#[test]
fn a_raw_block_ends_at_its_close_tag_outside_strings() {
    let src = in_component("<script>\n  fn tag(): string => \"</script>\"\n</script>");
    assert_eq!(count(&src, FN_DEF), 1);
}

#[test]
fn types_cover_unions_records_generics_and_optionals() {
    let src = in_component(
        "<script>\n type S = Idle | Loading | Failed(string)\n type L = { id: string, qty: int? }\n fn f(r: Result<Map<string, int>, E>): Line[]? => r\n</script>",
    );
    assert_eq!(count(&src, UNION_TYPE), 1);
    assert_eq!(count(&src, VARIANT), 1);
    assert_eq!(count(&src, RECORD_TYPE), 1);
    assert_eq!(count(&src, OPTIONAL_TYPE), 2);
    assert_eq!(count(&src, TYPE_ARGS), 2);
}

#[test]
fn match_arms_take_guards() {
    let src = in_component(
        "<script>\n fn p(t: string): Result<decimal, string> => match decimal.parse(t) {\n  some(d) if d >= 0d => ok(d),\n  _ => err(\"no\"),\n }\n</script>",
    );
    assert_eq!(count(&src, MATCH_ARM), 2);
    assert_eq!(count(&src, GUARD), 1);
    assert_eq!(count(&src, WILDCARD_PAT), 1);
}

#[test]
fn lambdas_records_maps_and_spreads() {
    let src = in_component(
        "<derived>\n a: int = xs.sum(l => l.price * l.qty)\n b: R[] = ys.map(d => { ...d, tags: [] })\n c: M = #{ \"k\": 1 }\n d: F = (x, y) => x + y\n</derived>",
    );
    assert_eq!(count(&src, LAMBDA), 3);
    assert_eq!(count(&src, SPREAD), 1);
    assert_eq!(count(&src, MAP_ENTRY), 1);
    assert_eq!(count(&src, NAMED_ARG), 0);
}

#[test]
fn styles_tell_rules_from_declarations() {
    let src = in_component(
        "<style>\n section { display: stack; a:hover { color: $color.accent } }\n @container (inline-size > 40rem) { section { columns: 16rem 1fr; } }\n</style>",
    );
    assert_eq!(count(&src, RULE), 3);
    assert_eq!(count(&src, DECLARATION), 3);
    assert_eq!(count(&src, AT_RULE), 1);
}

#[test]
fn tests_have_steps() {
    let src = "<weft version=\"1\">\n<tests for=\"Counter\">\n test \"inc\" {\n  given props { initial: 3 }\n  send increment\n  expect state.count == 4\n }\n property \"p\" {\n  forall start: int in -1000..1000\n  resolve lookup with ok([hit(\"A\")])\n  advance 250ms\n }\n</tests>\n</weft>\n";
    assert_eq!(count(src, TEST_ITEM), 2);
    assert_eq!(count(src, TEST_STMT), 6);
}

#[test]
fn routes_shortcuts_and_subscriptions() {
    let src = "<weft version=\"1\">\n<document>\n<routes>\n \"/\" -> Home\n \"/a/:id\" -> Account(id: string)\n _ -> NotFound\n</routes>\n</document>\n<component name=\"C\">\n<shortcuts>\n mod+k -> openSearch\n global mod+/ -> showHelp\n</shortcuts>\n<subscriptions>\n if running { time.every(1s) -> tick }\n nav.changes -> routeChanged\n</subscriptions>\n</component>\n</weft>\n";
    assert_eq!(count(src, ROUTE), 3);
    assert_eq!(count(src, SHORTCUT), 2);
    assert_eq!(first_text(src, CHORD), "mod+k");
    assert_eq!(count(src, SUBSCRIPTION_IF), 1);
    assert_eq!(count(src, SUBSCRIPTION), 2);
}

#[test]
fn markup_comments_are_trivia() {
    let src = "<weft version=\"1\">\n  <!-- a note -->\n  <document></document>\n</weft>\n";
    assert_eq!(count(src, ELEMENT), 2);
}

#[test]
fn message_expressions_parse_on_their_own() {
    let tree = weft_syntax::parse_expression("setQty(event.value)")
        .unwrap()
        .syntax();
    let kinds: Vec<_> = tree.descendants().map(|n| n.kind()).collect();
    assert_eq!(
        kinds,
        vec![ROOT, CALL_EXPR, NAME_REF, ARG_LIST, FIELD_EXPR, NAME_REF]
    );
    assert!(weft_syntax::parse_expression("a b").is_err());
}
