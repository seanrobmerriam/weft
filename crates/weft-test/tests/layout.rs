//! Layout-tree snapshots of whole modules: checked, mounted on the runtime, viewed,
//! styled and laid out. Set `UPDATE_GOLDEN=1` to rewrite the expected trees.

use std::path::PathBuf;

use weft_test::layout_module;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests")
}

fn snapshot(file: &str, target: Option<&str>, width: f32, golden: &str) {
    let src = std::fs::read_to_string(dir().join(file)).unwrap();
    let got = layout_module(&src, target, width).unwrap_or_else(|e| panic!("{file}: {e}"));
    let path = dir().join("layout").join(golden);
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("missing {}; run with UPDATE_GOLDEN=1", path.display()));
    assert_eq!(
        got, want,
        "{golden} changed; run with UPDATE_GOLDEN=1 if intended"
    );
}

#[test]
fn the_counter() {
    snapshot("modules/counter.weft", None, 320.0, "counter-320.txt");
}

#[test]
fn the_responsive_example_below_and_above_40rem() {
    snapshot("layout/responsive.weft", None, 600.0, "responsive-600.txt");
    snapshot("layout/responsive.weft", None, 800.0, "responsive-800.txt");
}

#[test]
fn a_badge_in_a_layer_chosen_by_if() {
    snapshot("layout/avatar.weft", None, 300.0, "avatar-300.txt");
}

#[test]
fn tokens_from_a_theme() {
    snapshot("layout/themed.weft", None, 300.0, "themed-300.txt");
}

#[test]
fn the_plain_document_from_the_standard() {
    snapshot(
        "../../weft-syntax/tests/examples/01-plain-document.weft",
        None,
        480.0,
        "plain-document-480.txt",
    );
}

#[test]
fn the_counters_numbers_are_exact() {
    let src = std::fs::read_to_string(dir().join("modules/counter.weft")).unwrap();
    let snap = layout_module(&src, Some("Counter"), 320.0).unwrap();
    // section: heading (32px type, 44.8 line), 16px gap, output (32px), 16px gap, then
    // two buttons of 22.4 + 8px padding + 2px border, 16px apart.
    let section = snap.lines().nth(1).unwrap();
    assert_eq!(section.trim(), "section 0,0 320x202.4");
    assert!(snap.contains("line 0,0 80x44.8 \"Count\""), "{snap}");
    assert!(snap.contains("line 0,60.8 16x44.8 \"0\""), "{snap}");
}

#[test]
fn a_template_feature_from_a_later_slice_is_reported() {
    let src = std::fs::read_to_string(dir().join("modules/account-search.weft")).unwrap();
    let e = layout_module(&src, None, 320.0).unwrap_err();
    assert!(
        e.contains("`match` in a template is not supported yet"),
        "{e}"
    );
}

#[test]
fn a_module_with_several_components_needs_a_name() {
    let src = "<weft version=\"1\">\n  <component name=\"A\"></component>\n  <component name=\"B\"></component>\n</weft>\n";
    let e = layout_module(src, None, 100.0).unwrap_err();
    assert!(e.contains("name one with --component: A, B"), "{e}");
    let e = layout_module(src, Some("C"), 100.0).unwrap_err();
    assert!(e.contains("no component named `C`"), "{e}");
}
