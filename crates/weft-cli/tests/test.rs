//! `weft check` type-checks files and `weft test` runs their tests blocks.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn weft() -> Command {
    Command::new(env!("CARGO_BIN_EXE_weft"))
}

fn scratch(name: &str, file: &str, src: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("weft-cli-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(file), src).unwrap();
    dir
}

const COUNTER: &str = include_str!("../../weft-test/tests/modules/counter.weft");

#[test]
fn test_runs_the_counters_tests() {
    let dir = scratch("test", "counter.weft", COUNTER);
    let out = weft().arg("test").arg(&dir).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{stdout}");
    assert!(
        stdout.contains("ok    Counter > increment adds one"),
        "{stdout}"
    );
    assert!(
        stdout.contains("skip  Counter > renders the label and the count"),
        "{stdout}"
    );
    assert!(stdout.contains("2 passed, 0 failed, 1 skipped"), "{stdout}");
}

#[test]
fn test_fails_when_a_test_fails() {
    let broken = COUNTER.replace("expect state.count == 4", "expect state.count == 5");
    let dir = scratch("testfail", "counter.weft", &broken);
    let out = weft().arg("test").arg(&dir).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stdout.contains("FAIL  Counter > increment adds one"),
        "{stdout}"
    );
    assert!(stdout.contains("expected `state.count == 5`"), "{stdout}");
}

#[test]
fn check_reports_type_errors_with_their_location() {
    let broken = COUNTER.replace("on:click=\"increment\"", "on:click=\"incremnt\"");
    let dir = scratch("check", "counter.weft", &broken);
    let out = weft().arg("check").arg(&dir).output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr.contains("counter.weft:19:27:"), "{stderr}");
    assert!(
        stderr.contains("`incremnt` is not a message of `Counter`"),
        "{stderr}"
    );
}

#[test]
fn check_passes_a_well_typed_file() {
    let dir = scratch("checkok", "counter.weft", COUNTER);
    let out = weft().arg("check").arg(&dir).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn test_runs_the_account_search_effects_test() {
    let src = include_str!("../../weft-test/tests/modules/account-search.weft");
    let dir = scratch("effects", "account-search.weft", src);
    let out = weft().arg("test").arg(&dir).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{stdout}");
    assert!(
        stdout.contains("ok    AccountSearch > only the settled query reaches the network"),
        "{stdout}"
    );
    assert!(stdout.contains("1 passed, 0 failed, 0 skipped"), "{stdout}");
}
