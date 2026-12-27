//! The constraint pass, written against the standard's "Layout model" section.
//!
//! Text is measured with the fixed test metrics: every character advances half the font
//! size, and a line is `line-height` tall (1.4 × the font size by default).

use weft_layout::{LayoutBox, layout};
use weft_style::{Cascade, ModuleStyles, NodeId, ScopeId, Tree, module_styles};
use weft_syntax::{SyntaxElement, SyntaxKind, SyntaxNode};

/// A component's static template and style, as a tree ready to lay out.
struct Fixture {
    tree: Tree,
    styles: ModuleStyles,
    scope: ScopeId,
    host: NodeId,
}

fn fixture(template: &str, style: &str) -> Fixture {
    let src = format!(
        "<weft version=\"1\">\n<component name=\"T\">\n<template>\n{template}\n</template>\n<style>\n{style}\n</style>\n</component>\n</weft>\n"
    );
    let styles = module_styles(&src).unwrap_or_else(|e| panic!("{e}"));
    let parse = weft_syntax::parse(&src).unwrap_or_else(|e| panic!("{e}"));
    let mut tree = Tree::new();
    let host = tree.element(None, "T", ScopeId::DOCUMENT);
    let scope = tree.new_scope(host);
    let template = find(&parse.syntax(), "template");
    build(&mut tree, host, scope, &template);
    Fixture {
        tree,
        styles,
        scope,
        host,
    }
}

fn find(node: &SyntaxNode, tag: &str) -> SyntaxNode {
    node.descendants()
        .find(|n| n.kind() == SyntaxKind::ELEMENT && tag_of(n) == tag)
        .unwrap()
}

fn tag_of(el: &SyntaxNode) -> String {
    el.children_with_tokens()
        .filter_map(SyntaxElement::into_token)
        .find(|t| t.kind() == SyntaxKind::TAG_NAME)
        .map(|t| t.text().to_string())
        .unwrap_or_default()
}

fn build(tree: &mut Tree, parent: NodeId, scope: ScopeId, el: &SyntaxNode) {
    let mut text = String::new();
    for child in el.children_with_tokens() {
        match child {
            SyntaxElement::Token(t)
                if matches!(t.kind(), SyntaxKind::TEXT | SyntaxKind::WHITESPACE) =>
            {
                if t.kind() == SyntaxKind::TEXT || !text.is_empty() {
                    text.push_str(t.text());
                }
            }
            SyntaxElement::Node(n) if n.kind() == SyntaxKind::ELEMENT => {
                flush(tree, parent, &mut text);
                let id = tree.element(Some(parent), &tag_of(&n), scope);
                for attr in n.children().filter(|a| a.kind() == SyntaxKind::ATTR) {
                    let mut name = String::new();
                    let mut value = String::new();
                    for t in attr
                        .children_with_tokens()
                        .filter_map(SyntaxElement::into_token)
                    {
                        match t.kind() {
                            SyntaxKind::ATTR_NAME => name = t.text().to_string(),
                            SyntaxKind::STRING => value = t.text().trim_matches('"').to_string(),
                            _ => {}
                        }
                    }
                    match name.as_str() {
                        "class" => value.split_whitespace().for_each(|c| tree.add_class(id, c)),
                        "id" => tree.set_id(id, &value),
                        _ => tree.set_attr(id, &name, &value),
                    }
                }
                build(tree, id, scope, &n);
            }
            _ => {}
        }
    }
    flush(tree, parent, &mut text);
}

fn flush(tree: &mut Tree, parent: NodeId, text: &mut String) {
    let t = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if !t.is_empty() {
        tree.text(parent, &t);
    }
    text.clear();
}

impl Fixture {
    fn layout(&self, width: f32) -> LayoutBox {
        let mut c = Cascade::new(&self.tree);
        c.sheet(self.scope, self.styles.sheet("T").unwrap());
        let styles = c.finish();
        layout(&self.tree, &styles, self.host, width)
    }

    /// The `n`th element with this tag, in document order.
    fn el(&self, tag: &str, n: usize) -> NodeId {
        self.tree
            .elements()
            .filter(|&id| self.tree.tag(id) == Some(tag))
            .nth(n)
            .unwrap_or_else(|| panic!("no {tag} #{n}"))
    }
}

/// Rounds to hundredths of a pixel, as snapshots print.
fn r2(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

fn rect(b: &LayoutBox, node: NodeId) -> (f32, f32, f32, f32) {
    let b = b.find(node).expect("node has a box");
    (r2(b.x), r2(b.y), r2(b.w), r2(b.h))
}

#[test]
fn a_stack_places_children_along_the_block_axis_with_gap() {
    let f = fixture(
        "<section><box></box><box></box></section>",
        "section { gap: 10px; padding: 5px; } box { block-size: 20px; }",
    );
    let l = f.layout(200.0);
    assert_eq!(rect(&l, f.el("section", 0)), (0.0, 0.0, 200.0, 60.0));
    assert_eq!(rect(&l, f.el("box", 0)), (5.0, 5.0, 190.0, 20.0));
    assert_eq!(rect(&l, f.el("box", 1)), (5.0, 35.0, 190.0, 20.0));
}

#[test]
fn a_border_takes_space_inside_the_border_box() {
    let f = fixture(
        "<section><box></box></section>",
        "section { border: 2px solid #000; inline-size: 100px; } box { block-size: 10px; }",
    );
    let l = f.layout(300.0);
    assert_eq!(rect(&l, f.el("section", 0)), (0.0, 0.0, 100.0, 14.0));
    assert_eq!(rect(&l, f.el("box", 0)), (2.0, 2.0, 96.0, 10.0));
}

#[test]
fn an_inline_stack_grows_and_aligns() {
    let f = fixture(
        "<row><box></box><box class=\"grow\"></box><box></box></row>",
        "row { axis: inline; gap: 10px; align: center; block-size: 50px; }\nbox { inline-size: 20px; block-size: 10px; }\n.grow { grow: 1; }",
    );
    let l = f.layout(200.0);
    assert_eq!(rect(&l, f.el("box", 0)), (0.0, 20.0, 20.0, 10.0));
    assert_eq!(rect(&l, f.el("box", 1)), (30.0, 20.0, 140.0, 10.0));
    assert_eq!(rect(&l, f.el("box", 2)), (180.0, 20.0, 20.0, 10.0));
}

#[test]
fn distribute_spreads_children_on_the_main_axis() {
    let f = fixture(
        "<row><box></box><box></box><box></box></row>",
        "row { axis: inline; distribute: space-between; }\nbox { inline-size: 20px; block-size: 10px; }",
    );
    let l = f.layout(100.0);
    assert_eq!(rect(&l, f.el("box", 1)).0, 40.0);
    assert_eq!(rect(&l, f.el("box", 2)).0, 80.0);
}

#[test]
fn shrink_takes_space_back_in_proportion_to_basis() {
    let f = fixture(
        "<row><box></box><box class=\"stiff\"></box></row>",
        "row { axis: inline; }\nbox { basis: 80px; block-size: 10px; }\n.stiff { shrink: 0; }",
    );
    let l = f.layout(100.0);
    assert_eq!(rect(&l, f.el("box", 0)).2, 20.0);
    assert_eq!(rect(&l, f.el("box", 1)).2, 80.0);
}

#[test]
fn an_inline_stack_wraps_onto_new_lines() {
    let f = fixture(
        "<row><box></box><box></box><box></box></row>",
        "row { axis: inline; wrap: wrap; gap: 10px; }\nbox { inline-size: 40px; block-size: 10px; }",
    );
    let l = f.layout(100.0);
    assert_eq!(rect(&l, f.el("box", 1)), (50.0, 0.0, 40.0, 10.0));
    assert_eq!(rect(&l, f.el("box", 2)), (0.0, 20.0, 40.0, 10.0));
    assert_eq!(rect(&l, f.el("row", 0)).3, 30.0);
}

#[test]
fn a_grid_sizes_fixed_and_fraction_tracks() {
    let f = fixture(
        "<section><nav>Menu</nav><main>Body</main></section>",
        "section { display: grid; columns: 100px 1fr 2fr; gap: 10px; }",
    );
    let l = f.layout(400.0);
    assert_eq!(rect(&l, f.el("nav", 0)), (0.0, 0.0, 100.0, 22.4));
    // (400 - 100 - 2 × 10) shared 1 : 2.
    assert_eq!(rect(&l, f.el("main", 0)), (110.0, 0.0, 93.33, 22.4));
}

#[test]
fn grid_areas_place_named_children() {
    let f = fixture(
        "<section><main>Body</main><nav>Menu</nav></section>",
        "section { display: grid; columns: 16rem 1fr; areas: \"nav main\"; }\nnav { area: nav; }\nmain { area: main; }",
    );
    let l = f.layout(600.0);
    assert_eq!(rect(&l, f.el("nav", 0)).0, 0.0);
    assert_eq!(rect(&l, f.el("main", 0)), (256.0, 0.0, 344.0, 22.4));
}

#[test]
fn grid_auto_placement_fills_rows_and_rows_size_to_content() {
    let f = fixture(
        "<section><a>One</a><b>Two and more words here</b><c>Three</c></section>",
        "section { display: grid; columns: 1fr 1fr; gap: 4px; }",
    );
    let l = f.layout(100.0);
    // Each column is 48px: 6 characters of 8px per line.
    let b = rect(&l, f.el("b", 0));
    assert_eq!((b.0, b.1, b.2), (52.0, 0.0, 48.0));
    assert_eq!(b.3, 112.0);
    let c = rect(&l, f.el("c", 0));
    assert_eq!((c.0, c.1), (0.0, 116.0));
    // An item stretches to fill its row's height.
    assert_eq!(rect(&l, f.el("a", 0)).3, 112.0);
}

#[test]
fn a_grid_line_and_span_place_an_item() {
    let f = fixture(
        "<section><a>A</a><b>B</b></section>",
        "section { display: grid; columns: 10px 10px 10px; }\na { column: 2 / 4; }\nb { column: span 3; row: 2; }",
    );
    let l = f.layout(100.0);
    assert_eq!(rect(&l, f.el("a", 0)), (10.0, 0.0, 20.0, 22.4));
    assert_eq!(rect(&l, f.el("b", 0)), (0.0, 22.4, 30.0, 22.4));
}

#[test]
fn a_layer_stacks_children_in_one_cell() {
    let f = fixture(
        "<avatar><photo></photo><badge></badge></avatar>",
        "avatar { display: layer; inline-size: fit; }\nphoto { inline-size: 64px; block-size: 64px; }\nbadge { inline-size: 16px; block-size: 16px; place: end end; }",
    );
    let l = f.layout(300.0);
    assert_eq!(rect(&l, f.el("avatar", 0)), (0.0, 0.0, 64.0, 64.0));
    assert_eq!(rect(&l, f.el("photo", 0)), (0.0, 0.0, 64.0, 64.0));
    assert_eq!(rect(&l, f.el("badge", 0)), (48.0, 48.0, 16.0, 16.0));
}

#[test]
fn flow_wraps_text_into_lines() {
    let f = fixture(
        "<p>The quick brown fox jumps</p>",
        "p { inline-size: 80px; }",
    );
    let l = f.layout(300.0);
    let p = l.find(f.el("p", 0)).unwrap();
    // 10 characters per line at 8px each.
    let lines: Vec<_> = p.children.iter().map(|b| b.text.clone().unwrap()).collect();
    assert_eq!(lines, ["The quick", "brown fox", "jumps"]);
    assert_eq!(r2(p.h), 67.2);
    assert_eq!(r2(p.children[1].y), 22.4);
}

#[test]
fn text_align_moves_lines_inside_the_box() {
    let f = fixture("<p>Hi</p>", "p { text-align: end; }");
    let l = f.layout(100.0);
    let line = &l.find(f.el("p", 0)).unwrap().children[0];
    assert_eq!((r2(line.x), r2(line.w)), (84.0, 16.0));
}

#[test]
fn a_flow_box_separates_block_children_by_one_line() {
    let f = fixture(
        "<article><heading>Title</heading><p>Text</p></article>",
        "article { display: flow; }",
    );
    let l = f.layout(300.0);
    let h = rect(&l, f.el("heading", 0));
    assert_eq!(h.3, 44.8);
    assert_eq!(rect(&l, f.el("p", 0)).1, 67.2);
}

#[test]
fn fit_shrinks_to_the_content_and_min_max_clamp() {
    let f = fixture(
        "<section><a>Hello</a><b>Hello</b><c>Hello</c></section>",
        "a { inline-size: fit; }\nb { min-inline-size: 100px; inline-size: 10px; }\nc { max-inline-size: 50%; }",
    );
    let l = f.layout(300.0);
    assert_eq!(rect(&l, f.el("a", 0)).2, 40.0);
    assert_eq!(rect(&l, f.el("b", 0)).2, 100.0);
    assert_eq!(rect(&l, f.el("c", 0)).2, 150.0);
}

#[test]
fn display_none_removes_the_box() {
    let f = fixture(
        "<section><a>A</a><b>B</b></section>",
        "section { gap: 10px; }\na { display: none; }",
    );
    let l = f.layout(100.0);
    assert!(l.find(f.el("a", 0)).is_none());
    assert_eq!(rect(&l, f.el("b", 0)).1, 0.0);
}

#[test]
fn a_container_query_switches_layout_at_the_parents_constraint() {
    let f = fixture(
        "<section><nav>Menu</nav><main>Body</main></section>",
        "section { display: grid; columns: 1fr; gap: 1rem; }\n@container (inline-size > 40rem) {\n  section { columns: 16rem 1fr; areas: \"nav main\"; }\n}",
    );
    let narrow = f.layout(600.0);
    assert_eq!(rect(&narrow, f.el("main", 0)), (0.0, 38.4, 600.0, 22.4));
    let wide = f.layout(800.0);
    assert_eq!(rect(&wide, f.el("main", 0)), (272.0, 0.0, 528.0, 22.4));
}

#[test]
fn snapshots_are_plain_text() {
    let f = fixture(
        "<section id=\"top\" class=\"card\"><p>Hello there</p></section>",
        "section { padding: 4px; }",
    );
    let snap = f.layout(100.0).snapshot(&f.tree);
    assert_eq!(
        snap,
        "T 0,0 100x30.4\n  section#top.card 0,0 100x30.4\n    p 4,4 92x22.4\n      line 4,4 88x22.4 \"Hello there\"\n"
    );
}

#[test]
fn layout_is_deterministic() {
    let f = fixture(
        "<section><p>One two three four five six</p><p>Seven</p></section>",
        "section { display: grid; columns: 1fr 2fr; }",
    );
    assert_eq!(
        f.layout(123.0).snapshot(&f.tree),
        f.layout(123.0).snapshot(&f.tree)
    );
}
