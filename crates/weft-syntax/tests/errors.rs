//! Weft has one parse and no error recovery: bad input fails with a located error.

fn error(src: &str) -> (usize, usize, String) {
    match weft_syntax::parse(src) {
        Ok(_) => panic!("expected an error for:\n{src}"),
        Err(e) => (e.line, e.column, e.message),
    }
}

fn assert_error(src: &str, line: usize, column: usize, needle: &str) {
    let (l, c, msg) = error(src);
    assert!(
        msg.contains(needle),
        "message {msg:?} should mention {needle:?}"
    );
    assert_eq!((l, c), (line, column), "wrong location for {msg:?}");
}

#[test]
fn a_file_must_start_with_the_root() {
    assert_error("<document></document>", 1, 1, "must start with `<weft");
}

#[test]
fn the_root_needs_a_version() {
    assert_error("<weft>\n</weft>", 1, 6, "`version`");
}

#[test]
fn unclosed_tags_point_at_the_open_tag() {
    assert_error(
        "<weft version=\"1\">\n  <document>\n</weft>",
        3,
        1,
        "expected `</document>`",
    );
    assert_error(
        "<weft version=\"1\">\n  <document>",
        2,
        3,
        "unclosed `<document>`",
    );
}

#[test]
fn mismatched_close_tags_name_both_tags() {
    assert_error(
        "<weft version=\"1\">\n<document>\n<body></section>\n</document>\n</weft>",
        3,
        7,
        "expected `</body>` to close the `<body>` on line 3, found `</section>`",
    );
}

#[test]
fn duplicate_attributes_are_errors() {
    assert_error(
        "<weft version=\"1\" version=\"2\">\n</weft>",
        1,
        19,
        "duplicate attribute `version`",
    );
}

#[test]
fn text_must_escape_angle_brackets_and_braces() {
    assert_error(
        "<weft version=\"1\">\n<p>a < b</p>\n</weft>",
        2,
        6,
        "write `\\<`",
    );
    assert_error(
        "<weft version=\"1\">\n<p>a } b</p>\n</weft>",
        2,
        6,
        "write `\\}`",
    );
    assert_error(
        "<weft version=\"1\">\n<p>a \\n b</p>\n</weft>",
        2,
        6,
        "unknown escape",
    );
}

#[test]
fn escapes_are_text() {
    assert!(weft_syntax::parse("<weft version=\"1\">\n<p>a \\< b \\{c\\}</p>\n</weft>").is_ok());
}

#[test]
fn unterminated_strings_and_blocks() {
    assert_error(
        "<weft version=\"1\">\n<state> s: string = \"abc </state>\n</weft>",
        2,
        21,
        "unterminated string",
    );
    assert_error(
        "<weft version=\"1\" name=\"x>\n</weft>",
        1,
        24,
        "unterminated string",
    );
}

#[test]
fn actions_need_an_arrow() {
    assert_error(
        "<weft version=\"1\">\n<actions>\n  increment count += 1\n</actions>\n</weft>",
        3,
        13,
        "expected `=>`",
    );
}

#[test]
fn styles_have_no_important() {
    assert_error(
        "<weft version=\"1\">\n<style> a { color: red !important; } </style>\n</weft>",
        2,
        24,
        "no `!important`",
    );
}

#[test]
fn errors_display_as_line_and_column() {
    let e = weft_syntax::parse("<weft>\n</weft>").unwrap_err();
    assert_eq!(
        e.to_string(),
        "1:6: the `<weft>` root needs a `version` attribute"
    );
}
