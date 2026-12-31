//! `weft run` opens a module in a window. Without a display, it fails cleanly.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn weft() -> Command {
    Command::new(env!("CARGO_BIN_EXE_weft"))
}

fn scratch(name: &str, src: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("weft-cli-run-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("m.weft");
    fs::write(&file, src).unwrap();
    file
}

const COUNTER: &str = include_str!("../../weft-test/tests/modules/counter.weft");

#[test]
fn run_names_a_missing_component_before_opening_a_window() {
    let file = scratch("missing", COUNTER);
    let out = weft()
        .args(["run", "--component", "Nope"])
        .arg(&file)
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("no component named `Nope`"), "{stderr}");
}

#[test]
fn run_reports_check_errors_before_opening_a_window() {
    let file = scratch(
        "typo",
        &COUNTER.replace("on:click=\"increment\"", "on:click=\"incremnt\""),
    );
    let out = weft().arg("run").arg(&file).output().unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("`incremnt` is not a message of `Counter`"),
        "{stderr}"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn run_without_a_display_says_so() {
    let file = scratch("headless", COUNTER);
    let out = weft()
        .arg("run")
        .arg(&file)
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("WAYLAND_SOCKET")
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("can't open a window"), "{stderr}");
}
