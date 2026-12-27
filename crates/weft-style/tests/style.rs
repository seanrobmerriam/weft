//! The cascade, written against the standard's "Styling and cascade" section.

use weft_style::{
    Align, Axis, Cascade, Display, Length, ModuleStyles, NodeId, Prefs, ScopeId, Size, Styles,
    Tree, module_styles,
};

fn styles_of(src: &str) -> ModuleStyles {
    module_styles(src).unwrap_or_else(|e| panic!("{e}"))
}

fn style_error(src: &str) -> String {
    match module_styles(src) {
        Ok(_) => panic!("expected a style error"),
        Err(e) => e.to_string(),
    }
}

/// A component's style block wrapped in a module.
fn component(name: &str, style: &str) -> String {
    format!(
        "<weft version=\"1\">\n  <component name=\"{name}\">\n    <style>\n{style}\n    </style>\n  </component>\n</weft>\n"
    )
}

/// The Counter's tree: a host box, then `section > heading, output, button, button`.
struct Counter {
    tree: Tree,
    scope: ScopeId,
    host: NodeId,
    section: NodeId,
    heading: NodeId,
    output: NodeId,
}

fn counter_tree() -> Counter {
    let mut tree = Tree::new();
    let host = tree.element(None, "Counter", ScopeId::DOCUMENT);
    let scope = tree.new_scope(host);
    let section = tree.element(Some(host), "section", scope);
    let heading = tree.element(Some(section), "heading", scope);
    tree.text(heading, "Count");
    let output = tree.element(Some(section), "output", scope);
    tree.text(output, "0");
    for label in ["Decrease", "Increase"] {
        let b = tree.element(Some(section), "button", scope);
        tree.text(b, label);
    }
    Counter {
        tree,
        scope,
        host,
        section,
        heading,
        output,
    }
}

fn cascade<'t>(tree: &'t Tree, sheets: &[(ScopeId, &'t weft_style::Sheet)]) -> Styles<'t> {
    let mut c = Cascade::new(tree);
    for (scope, sheet) in sheets {
        c.sheet(*scope, sheet);
    }
    c.finish()
}

const COUNTER_STYLE: &str = "section { display: stack; gap: 1rem; }\noutput { font-size: 2rem; }";

#[test]
fn the_counters_style_resolves_as_the_standard_says() {
    let m = styles_of(&component("Counter", COUNTER_STYLE));
    let c = counter_tree();
    let styles = cascade(&c.tree, &[(c.scope, m.sheet("Counter").unwrap())]);
    let section = styles.resolve(c.section, None);
    assert_eq!(section.display, Display::Stack);
    assert_eq!(section.axis, Axis::Block);
    assert_eq!(section.gap.block, 16.0);
    assert_eq!(styles.resolve(c.output, None).font_size, 32.0);
    // The heading keeps the engine's default size for a level-one heading.
    assert_eq!(styles.resolve(c.heading, None).font_size, 32.0);
}

#[test]
fn engine_defaults_make_text_elements_flow_and_the_rest_stack() {
    let c = counter_tree();
    let styles = cascade(&c.tree, &[]);
    assert_eq!(styles.resolve(c.section, None).display, Display::Stack);
    assert_eq!(styles.resolve(c.heading, None).display, Display::Flow);
    assert_eq!(styles.resolve(c.output, None).display, Display::Flow);
    assert_eq!(styles.resolve(c.section, None).font_size, 16.0);
    // `flow` separates block children by one line by default.
    let heading = styles.resolve(c.heading, None);
    assert_eq!(heading.gap.block, heading.line_height);
}

#[test]
fn heading_levels_follow_section_depth() {
    let mut tree = Tree::new();
    let doc = ScopeId::DOCUMENT;
    let article = tree.element(None, "article", doc);
    let h1 = tree.element(Some(article), "heading", doc);
    let section = tree.element(Some(article), "section", doc);
    let h2 = tree.element(Some(section), "heading", doc);
    let inner = tree.element(Some(section), "section", doc);
    let h3 = tree.element(Some(inner), "heading", doc);
    let styles = cascade(&tree, &[]);
    assert_eq!(styles.resolve(h1, None).font_size, 32.0);
    assert_eq!(styles.resolve(h2, None).font_size, 24.0);
    assert_eq!(styles.resolve(h3, None).font_size, 20.0);
}

#[test]
fn later_rules_win_and_specificity_does_not_exist() {
    let m = styles_of(&component(
        "Counter",
        "#total { font-size: 3rem; }\noutput { font-size: 2rem; }",
    ));
    let mut c = counter_tree();
    c.tree.set_id(c.output, "total");
    let styles = cascade(&c.tree, &[(c.scope, m.sheet("Counter").unwrap())]);
    assert_eq!(styles.resolve(c.output, None).font_size, 32.0);
}

#[test]
fn a_components_rules_only_reach_its_own_template() {
    // The document styles `section`, but the Counter's section belongs to the Counter.
    let doc = styles_of(&component("Page", "section { gap: 3rem; }"));
    let c = counter_tree();
    let styles = cascade(&c.tree, &[(ScopeId::DOCUMENT, doc.sheet("Page").unwrap())]);
    assert_eq!(styles.resolve(c.section, None).gap.block, 0.0);
}

#[test]
fn the_parent_styles_the_host_over_the_components_own_host_rule() {
    let child = styles_of(&component("Counter", ":host { padding: 2rem; }"));
    let parent = styles_of(&component("Page", "Counter { padding: 1rem; }"));
    let c = counter_tree();
    // The parent's sheet comes first in source order; the instance layer still wins.
    let styles = cascade(
        &c.tree,
        &[
            (ScopeId::DOCUMENT, parent.sheet("Page").unwrap()),
            (c.scope, child.sheet("Counter").unwrap()),
        ],
    );
    let host = styles.resolve(c.host, None);
    assert_eq!(host.padding.inline_start, 16.0);
    assert_eq!(host.padding.block_start, 16.0);
}

#[test]
fn parts_are_the_only_other_door() {
    let parent = styles_of(&component(
        "Page",
        "Counter::part(total) { font-size: 3rem; }\noutput { font-size: 1rem; }",
    ));
    let mut c = counter_tree();
    c.tree.set_attr(c.output, "part", "total");
    let styles = cascade(
        &c.tree,
        &[(ScopeId::DOCUMENT, parent.sheet("Page").unwrap())],
    );
    assert_eq!(styles.resolve(c.output, None).font_size, 48.0);
}

#[test]
fn typography_inherits_and_box_properties_do_not() {
    let m = styles_of(&component(
        "Counter",
        "section { font-size: 20px; padding: 4px; color: #ff0000; line-height: 1.5; }",
    ));
    let c = counter_tree();
    let styles = cascade(&c.tree, &[(c.scope, m.sheet("Counter").unwrap())]);
    let out = styles.resolve(c.output, None);
    let section = styles.resolve(c.section, None);
    assert_eq!(out.padding.inline_start, 0.0);
    assert_eq!(out.color, section.color);
    // A unitless line height inherits as a factor, so it scales with the child's size.
    assert_eq!(out.line_height, 20.0 * 1.5);
}

#[test]
fn em_resolves_against_the_parent_for_font_size() {
    let m = styles_of(&component(
        "Counter",
        "section { font-size: 20px; }\noutput { font-size: 1.5em; padding: 1em; }",
    ));
    let c = counter_tree();
    let styles = cascade(&c.tree, &[(c.scope, m.sheet("Counter").unwrap())]);
    let out = styles.resolve(c.output, None);
    assert_eq!(out.font_size, 30.0);
    assert_eq!(out.padding.block_start, 30.0);
}

#[test]
fn tokens_come_from_the_theme_and_can_be_redefined_for_a_subtree() {
    let src = "<weft version=\"1\">\n  <theme name=\"ledger\">\n    space.2: 0.5rem\n    space.wide: 2rem\n  </theme>\n  <component name=\"Counter\">\n    <style>\n      section { padding: $space.2 * 2; gap: $space.2; }\n      output { $space.2: 1px; padding: $space.2; }\n    </style>\n  </component>\n</weft>\n";
    let m = styles_of(src);
    let c = counter_tree();
    let mut cas = Cascade::new(&c.tree);
    cas.theme(&m.themes[0]);
    cas.sheet(c.scope, m.sheet("Counter").unwrap());
    let styles = cas.finish();
    let section = styles.resolve(c.section, None);
    assert_eq!(section.padding.block_start, 16.0);
    assert_eq!(section.gap.block, 8.0);
    assert_eq!(styles.resolve(c.output, None).padding.block_start, 1.0);
}

#[test]
fn the_reader_can_raise_font_sizes_but_never_lower_them() {
    let m = styles_of(&component("Counter", COUNTER_STYLE));
    let c = counter_tree();
    let mut cas = Cascade::new(&c.tree);
    cas.sheet(c.scope, m.sheet("Counter").unwrap());
    cas.prefs(Prefs {
        min_font_size: Some(24.0),
        ..Prefs::default()
    });
    let styles = cas.finish();
    assert_eq!(styles.resolve(c.section, None).font_size, 24.0);
    assert_eq!(styles.resolve(c.output, None).font_size, 32.0);
}

#[test]
fn container_queries_read_the_constraint_passed_down() {
    let m = styles_of(&component(
        "Counter",
        "section { gap: 1rem; }\n@container (inline-size > 40rem) {\n  section { gap: 2rem; axis: inline; }\n}",
    ));
    let c = counter_tree();
    let styles = cascade(&c.tree, &[(c.scope, m.sheet("Counter").unwrap())]);
    assert_eq!(styles.resolve(c.section, Some(600.0)).gap.block, 16.0);
    let wide = styles.resolve(c.section, Some(700.0));
    assert_eq!(wide.gap.block, 32.0);
    assert_eq!(wide.axis, Axis::Inline);
}

#[test]
fn preference_queries_follow_the_readers_settings() {
    let m = styles_of(&component(
        "Counter",
        "section { gap: 1rem; }\n@prefers (motion: reduce) { section { gap: 0px; } }",
    ));
    let c = counter_tree();
    let mut cas = Cascade::new(&c.tree);
    cas.sheet(c.scope, m.sheet("Counter").unwrap());
    cas.prefs(Prefs {
        reduced_motion: true,
        ..Prefs::default()
    });
    assert_eq!(cas.finish().resolve(c.section, None).gap.block, 0.0);
}

#[test]
fn nesting_with_ampersand() {
    let m = styles_of(&component(
        "Counter",
        "section {\n  gap: 1rem;\n  & > output { font-size: 3rem; }\n  &:hover { gap: 2rem; }\n}",
    ));
    let c = counter_tree();
    let styles = cascade(&c.tree, &[(c.scope, m.sheet("Counter").unwrap())]);
    assert_eq!(styles.resolve(c.output, None).font_size, 48.0);
    assert_eq!(styles.resolve(c.section, None).gap.block, 16.0);
}

#[test]
fn structural_and_logical_selectors() {
    let m = styles_of(&component(
        "Counter",
        "button:first { grow: 1; }\nbutton:last { grow: 2; }\n:nth(2n+1) { shrink: 0; }\nbutton:not(:last) { basis: 4rem; }\noutput + button { align: center; }\nheading ~ button { place: end; }\nsection:has(> output) { gap: 5px; }\n:is(heading, output) { text-align: center; }",
    ));
    let c = counter_tree();
    let styles = cascade(&c.tree, &[(c.scope, m.sheet("Counter").unwrap())]);
    let kids = c.tree.children(c.section).to_vec();
    let (first, last) = (styles.resolve(kids[2], None), styles.resolve(kids[3], None));
    // `:first` means the first element child, so no button is `button:first`.
    assert_eq!(first.grow, 0.0);
    assert_eq!(last.grow, 2.0);
    assert_eq!(styles.resolve(kids[0], None).shrink, 0.0);
    assert_eq!(first.shrink, 0.0);
    assert_eq!(last.shrink, 1.0);
    assert_eq!(first.basis, Size::Length(64.0));
    assert_eq!(last.basis, Size::Auto);
    assert_eq!(first.align, Some(Align::Center));
    assert_eq!(last.align, None);
    assert_eq!(last.place.block, Align::End);
    assert_eq!(styles.resolve(c.section, None).gap.block, 5.0);
    assert_eq!(
        styles.resolve(c.heading, None).text_align,
        weft_style::TextAlign::Center
    );
}

#[test]
fn grid_properties_are_typed() {
    let m = styles_of(&component(
        "Example",
        "section { display: grid; columns: 16rem 1fr; areas: \"nav main\"; gap: 1rem 2rem; }\nnav { area: nav; }",
    ));
    let mut tree = Tree::new();
    let host = tree.element(None, "Example", ScopeId::DOCUMENT);
    let scope = tree.new_scope(host);
    let section = tree.element(Some(host), "section", scope);
    let nav = tree.element(Some(section), "nav", scope);
    let styles = cascade(&tree, &[(scope, m.sheet("Example").unwrap())]);
    let s = styles.resolve(section, None);
    assert_eq!(s.display, Display::Grid);
    assert_eq!(
        s.columns,
        vec![weft_style::Track::Length(256.0), weft_style::Track::Fr(1.0)]
    );
    assert_eq!(s.areas, vec![vec!["nav".to_string(), "main".to_string()]]);
    assert_eq!((s.gap.block, s.gap.inline), (16.0, 32.0));
    assert_eq!(styles.resolve(nav, None).area.as_deref(), Some("nav"));
}

#[test]
fn sizes_take_lengths_percentages_and_keywords() {
    let m = styles_of(&component(
        "Counter",
        "section { inline-size: 50%; max-inline-size: 30rem; block-size: fit; }\noutput { inline-size: min-content; min-block-size: 2lh; }",
    ));
    let c = counter_tree();
    let styles = cascade(&c.tree, &[(c.scope, m.sheet("Counter").unwrap())]);
    let s = styles.resolve(c.section, None);
    assert_eq!(s.inline_size, Size::Percent(50.0));
    assert_eq!(s.max_inline_size, Size::Length(480.0));
    assert_eq!(s.block_size, Size::Fit);
    let out = styles.resolve(c.output, None);
    assert_eq!(out.inline_size, Size::MinContent);
    assert_eq!(out.min_block_size, Size::Length(out.line_height * 2.0));
    let _ = Length::Px(0.0);
}

// ----- Compile errors -----

#[test]
fn margins_do_not_exist() {
    let e = style_error(&component("A", "p { margin: 1rem; }"));
    assert!(e.contains("there is no `margin`"), "{e}");
    assert!(e.starts_with("4:5:"), "{e}");
}

#[test]
fn a_value_of_the_wrong_type_is_an_error_not_a_dropped_declaration() {
    let e = style_error(&component("A", "p { gap: red; }"));
    assert!(e.contains("`gap` takes a length"), "{e}");
    let e = style_error(&component("A", "p { display: block; }"));
    assert!(
        e.contains("`display` takes flow, stack, grid, layer or none"),
        "{e}"
    );
}

#[test]
fn important_does_not_exist() {
    let e = style_error(&component("A", "p { gap: 1rem !important; }"));
    assert!(e.contains("no `!important`"), "{e}");
}

#[test]
fn physical_directions_do_not_exist() {
    let e = style_error(&component("A", "p { padding-left: 1rem; }"));
    assert!(e.contains("use `padding-inline-start`"), "{e}");
}

#[test]
fn unknown_selectors_and_units_are_errors() {
    let e = style_error(&component("A", "p:hovered { gap: 1rem; }"));
    assert!(e.contains("unknown state `:hovered`"), "{e}");
    let e = style_error(&component("A", "p { gap: 1furlong; }"));
    assert!(e.contains("unknown unit `furlong`"), "{e}");
}

#[test]
fn arithmetic_is_typed() {
    let e = style_error(&component("A", "p { gap: 1rem * 1rem; }"));
    assert!(e.contains("can't multiply a length by a length"), "{e}");
}

#[test]
fn unknown_tokens_are_errors() {
    let e = style_error(&component("A", "p { gap: $space.9; }"));
    assert!(e.contains("unknown token `$space.9`"), "{e}");
}

#[test]
fn every_example_in_the_standard_has_valid_styles() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../weft-syntax/tests/examples");
    let mut n = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let src = std::fs::read_to_string(&path).unwrap();
        if let Err(e) = module_styles(&src) {
            panic!("{}: {e}", path.display());
        }
        n += 1;
    }
    assert!(n >= 24);
}
