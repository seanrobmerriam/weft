//! `weft layout` prints layout trees; `weft check` also checks style blocks.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn weft() -> Command {
    Command::new(env!("CARGO_BIN_EXE_weft"))
}

fn scratch(name: &str, src: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("weft-cli-layout-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("m.weft");
    fs::write(&file, src).unwrap();
    file
}

const COUNTER: &str = include_str!("../../weft-test/tests/modules/counter.weft");

#[test]
fn layout_prints_the_counters_tree() {
    let file = scratch("counter", COUNTER);
    let out = weft()
        .args(["layout", "--width", "320"])
        .arg(&file)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.starts_with("Counter 0,0 320x202.4\n"), "{stdout}");
    assert!(stdout.contains("line 0,0 80x44.8 \"Count\""), "{stdout}");
}

#[test]
fn layout_names_a_missing_component() {
    let file = scratch("missing", COUNTER);
    let out = weft()
        .args(["layout", "--component", "Nope"])
        .arg(&file)
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("no component named `Nope`"), "{stderr}");
}

#[test]
fn check_reports_style_errors() {
    let file = scratch("style", &COUNTER.replace("gap: 1rem", "margin: 1rem"));
    let out = weft().arg("check").arg(&file).output().unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("there is no `margin`"), "{stderr}");
    assert!(stderr.contains(":23:33:"), "{stderr}");
}
