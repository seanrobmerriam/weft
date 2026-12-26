//! Round-trip tests over every example in the standard (`docs/standard.md`).
//!
//! For each example:
//! 1. it parses;
//! 2. the tree is lossless: its text is exactly the source;
//! 3. formatting is idempotent;
//! 4. formatting keeps the meaning: the significant tokens are unchanged;
//! 5. the formatted text matches the golden file in `tests/formatted/`.
//!
//! Run with `UPDATE_GOLDEN=1` to rewrite the golden files after a deliberate style change.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

fn examples() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/examples");
    let mut files: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "weft"))
        .collect();
    files.sort();
    assert!(
        files.len() >= 24,
        "expected every example from the standard"
    );
    files
}

fn each(check: impl Fn(&Path, &str)) {
    for path in examples() {
        let src = fs::read_to_string(&path).unwrap();
        check(&path, &src);
    }
}

#[test]
fn every_example_parses() {
    each(|path, src| {
        if let Err(e) = weft_syntax::parse(src) {
            panic!("{}: {e}", path.display());
        }
    });
}

#[test]
fn every_tree_is_lossless() {
    each(|path, src| {
        let tree = weft_syntax::parse(src).unwrap().syntax();
        assert_eq!(tree.to_string(), src, "{}", path.display());
    });
}

#[test]
fn formatting_is_idempotent() {
    each(|path, src| {
        let once = weft_syntax::format(src).unwrap();
        let twice = weft_syntax::format(&once).unwrap_or_else(|e| {
            panic!(
                "{}: formatted output does not parse: {e}\n{once}",
                path.display()
            )
        });
        assert_eq!(once, twice, "{}", path.display());
    });
}

#[test]
fn formatting_keeps_meaning() {
    each(|path, src| {
        let before = common::meaning(src);
        let after = common::meaning(&weft_syntax::format(src).unwrap());
        assert_eq!(before, after, "{}", path.display());
    });
}

#[test]
fn formatting_matches_golden_files() {
    let update = std::env::var_os("UPDATE_GOLDEN").is_some();
    each(|path, src| {
        let formatted = weft_syntax::format(src).unwrap();
        let golden = path
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("formatted")
            .join(path.file_name().unwrap());
        if update {
            fs::write(&golden, &formatted).unwrap();
        } else {
            let expected = fs::read_to_string(&golden).unwrap_or_default();
            assert_eq!(
                formatted,
                expected,
                "{} differs from {}; rerun with UPDATE_GOLDEN=1 if the change is intended",
                path.display(),
                golden.display()
            );
        }
    });
}
