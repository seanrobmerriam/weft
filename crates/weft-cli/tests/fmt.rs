//! `weft fmt` formats files in place; `--check` reports files that need formatting.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn weft() -> Command {
    Command::new(env!("CARGO_BIN_EXE_weft"))
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("weft-cli-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("ui")).unwrap();
    dir
}

const MESSY: &str = "<weft version=\"1\"><document>\n<body><p>hi</p></body></document></weft>";
const TIDY: &str =
    "<weft version=\"1\">\n  <document>\n    <body><p>hi</p></body>\n  </document>\n</weft>\n";

#[test]
fn fmt_rewrites_files_in_place_and_walks_directories() {
    let dir = scratch("inplace");
    fs::write(dir.join("ui/page.weft"), MESSY).unwrap();
    fs::write(dir.join("notes.txt"), MESSY).unwrap();
    let out = weft().arg("fmt").arg(&dir).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(fs::read_to_string(dir.join("ui/page.weft")).unwrap(), TIDY);
    assert_eq!(fs::read_to_string(dir.join("notes.txt")).unwrap(), MESSY);
}

#[test]
fn check_lists_unformatted_files_and_fails_without_writing() {
    let dir = scratch("check");
    let messy = dir.join("messy.weft");
    fs::write(&messy, MESSY).unwrap();
    fs::write(dir.join("tidy.weft"), TIDY).unwrap();
    let out = weft().args(["fmt", "--check"]).arg(&dir).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("messy.weft"), "{stdout}");
    assert!(!stdout.contains("tidy.weft"), "{stdout}");
    assert_eq!(fs::read_to_string(&messy).unwrap(), MESSY);
}

#[test]
fn check_passes_on_formatted_files() {
    let dir = scratch("clean");
    fs::write(dir.join("tidy.weft"), TIDY).unwrap();
    let out = weft().args(["fmt", "--check"]).arg(&dir).output().unwrap();
    assert!(out.status.success());
}

#[test]
fn syntax_errors_are_reported_with_their_location() {
    let dir = scratch("error");
    let bad = dir.join("bad.weft");
    fs::write(&bad, "<weft version=\"1\">\n  <document>\n</weft>\n").unwrap();
    let out = weft().arg("fmt").arg(&bad).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("bad.weft:3:1: expected `</document>`"),
        "{stderr}"
    );
}

#[test]
fn stdin_is_formatted_to_stdout() {
    use std::io::Write;
    let mut child = weft()
        .args(["fmt", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(MESSY.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), TIDY);
}
