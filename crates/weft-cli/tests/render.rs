//! `weft render` writes a PNG of a module's document or component.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn weft() -> Command {
    Command::new(env!("CARGO_BIN_EXE_weft"))
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("weft-cli-render-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("m.weft"),
        include_str!("../../weft-test/tests/modules/counter.weft"),
    )
    .unwrap();
    dir
}

#[test]
fn render_writes_the_counters_png() {
    let dir = scratch("counter");
    let out = weft()
        .args(["render", "--width", "320", "--out"])
        .arg(dir.join("c.png"))
        .arg(dir.join("m.weft"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let png = fs::read(dir.join("c.png")).unwrap();
    let golden = include_bytes!("../../weft-test/tests/pixels/counter-320.png");
    assert!(png == golden, "the PNG differs from the pixel snapshot");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("320x203"), "{stdout}");
}

#[test]
fn render_names_a_missing_component_and_writes_nothing() {
    let dir = scratch("missing");
    let out = weft()
        .args(["render", "--component", "Nope", "--out"])
        .arg(dir.join("c.png"))
        .arg(dir.join("m.weft"))
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("no component named `Nope`"));
    assert!(!dir.join("c.png").exists());
}
