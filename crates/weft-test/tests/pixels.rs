//! Pixel snapshots from the deterministic rasterizer. Set `UPDATE_GOLDEN=1` to rewrite
//! the expected images.

use std::path::PathBuf;

use weft_test::render_module;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests")
}

fn pixels(file: &str, width: f32, golden: &str) {
    let src = std::fs::read_to_string(dir().join(file)).unwrap();
    let got = render_module(&src, None, width).unwrap_or_else(|e| panic!("{file}: {e}"));
    let path = dir().join("pixels").join(golden);
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &got).unwrap();
        return;
    }
    let want = std::fs::read(&path)
        .unwrap_or_else(|_| panic!("missing {}; run with UPDATE_GOLDEN=1", path.display()));
    assert!(
        got == want,
        "{golden} changed; run with UPDATE_GOLDEN=1 if intended"
    );
}

#[test]
fn the_counter_on_screen() {
    pixels("modules/counter.weft", 320.0, "counter-320.png");
}

#[test]
fn a_styled_panel() {
    pixels("layout/swatch.weft", 240.0, "swatch-240.png");
}

#[test]
fn rendering_twice_gives_the_same_bytes() {
    let src = include_str!("modules/counter.weft");
    assert_eq!(
        render_module(src, None, 320.0).unwrap(),
        render_module(src, None, 320.0).unwrap()
    );
}
