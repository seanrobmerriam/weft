//! A recursive-descent parser that builds a lossless rowan tree.
//!
//! The standard forbids error recovery, so the parser stops at the first error. Trivia
//! (whitespace and comments) is attached to whichever node is open when the next
//! significant token is consumed, so the tree's text is always exactly the source.

use rowan::{Checkpoint, GreenNode, GreenNodeBuilder, Language};

use crate::SyntaxKind::{self, *};
use crate::lexer::{RAW_TAGS, Token};
use crate::{SyntaxError, WeftLang};

type PResult<T = ()> = Result<T, SyntaxError>;

pub(crate) fn parse(src: &str, tokens: Vec<Token>) -> PResult<GreenNode> {
    let mut p = Parser {
        src,
        tokens,
        pos: 0,
        builder: GreenNodeBuilder::new(),
    };
    p.root()?;
    Ok(p.builder.finish())
}

/// Parses a stand-alone expression into a `ROOT` node.
pub(crate) fn parse_expression(src: &str, tokens: Vec<Token>) -> PResult<GreenNode> {
    let mut p = Parser {
        src,
        tokens,
        pos: 0,
        builder: GreenNodeBuilder::new(),
    };
    p.builder.start_node(WeftLang::kind_to_raw(ROOT));
    p.expr()?;
    if !p.at(EOF) {
        return p.err(format!("unexpected {} after the expression", p.found()));
    }
    p.eat_trivia();
    p.finish();
    Ok(p.builder.finish())
}

struct Parser<'a> {
    src: &'a str,
    tokens: Vec<Token>,
    pos: usize,
    builder: GreenNodeBuilder<'static>,
}

const POLICIES: &[&str] = &["latest", "first", "queue"];

impl<'a> Parser<'a> {
    // ----- Cursor -----

    fn sig_index(&self, n: usize) -> Option<usize> {
        let mut seen = 0;
        for (i, t) in self.tokens.iter().enumerate().skip(self.pos) {
            if t.kind.is_trivia() {
                continue;
            }
            if seen == n {
                return Some(i);
            }
            seen += 1;
        }
        None
    }

    fn nth(&self, n: usize) -> SyntaxKind {
        self.sig_index(n).map_or(EOF, |i| self.tokens[i].kind)
    }

    fn nth_text(&self, n: usize) -> &'a str {
        self.sig_index(n)
            .map_or("", |i| &self.src[self.tokens[i].start..self.tokens[i].end])
    }

    fn at(&self, kind: SyntaxKind) -> bool {
        self.nth(0) == kind
    }

    fn at_word(&self, word: &str) -> bool {
        self.at(IDENT) && self.nth_text(0) == word
    }

    /// Whether a newline separates the n-th significant token from the one before it.
    fn nl_before(&self, n: usize) -> bool {
        let Some(i) = self.sig_index(n) else {
            return true;
        };
        let mut j = i;
        while j > 0 {
            j -= 1;
            let t = self.tokens[j];
            if !t.kind.is_trivia() {
                return false;
            }
            if self.src[t.start..t.end].contains('\n') {
                return true;
            }
        }
        true
    }

    fn offset(&self) -> usize {
        self.sig_index(0)
            .map_or(self.src.len(), |i| self.tokens[i].start)
    }

    fn err<T>(&self, msg: impl Into<String>) -> PResult<T> {
        Err(SyntaxError::new(self.src, self.offset(), msg))
    }

    fn found(&self) -> String {
        match self.nth(0) {
            EOF => "end of file".to_string(),
            _ => format!("`{}`", self.nth_text(0)),
        }
    }

    // ----- Building -----

    fn eat_trivia(&mut self) {
        while let Some(t) = self.tokens.get(self.pos).copied() {
            if !t.kind.is_trivia() {
                break;
            }
            self.emit(t);
            self.pos += 1;
        }
    }

    fn emit(&mut self, t: Token) {
        self.builder
            .token(WeftLang::kind_to_raw(t.kind), &self.src[t.start..t.end]);
    }

    fn bump(&mut self) {
        self.eat_trivia();
        if let Some(t) = self.tokens.get(self.pos).copied() {
            self.emit(t);
            self.pos += 1;
        }
    }

    fn expect(&mut self, kind: SyntaxKind, what: &str) -> PResult {
        if self.at(kind) {
            self.bump();
            Ok(())
        } else {
            self.err(format!("expected {what}, found {}", self.found()))
        }
    }

    fn expect_word(&mut self, word: &str) -> PResult {
        if self.at_word(word) {
            self.bump();
            Ok(())
        } else {
            self.err(format!("expected `{word}`, found {}", self.found()))
        }
    }

    fn start(&mut self, kind: SyntaxKind) {
        self.eat_trivia();
        self.builder.start_node(WeftLang::kind_to_raw(kind));
    }

    fn finish(&mut self) {
        self.builder.finish_node();
    }

    fn checkpoint(&mut self) -> Checkpoint {
        self.eat_trivia();
        self.builder.checkpoint()
    }

    fn start_at(&mut self, cp: Checkpoint, kind: SyntaxKind) {
        self.builder.start_node_at(cp, WeftLang::kind_to_raw(kind));
    }

    // ----- Markup -----

    fn root(&mut self) -> PResult {
        self.builder.start_node(WeftLang::kind_to_raw(ROOT));
        if !(self.at(L_ANGLE) && self.nth_text(1) == "weft") {
            return self.err("a Weft file must start with `<weft version=\"1\">`");
        }
        self.element(true)?;
        if !self.at(EOF) {
            return self.err(format!("unexpected {} after `</weft>`", self.found()));
        }
        self.eat_trivia();
        self.finish();
        Ok(())
    }

    fn element(&mut self, is_root: bool) -> PResult {
        let open = self.offset();
        self.start(ELEMENT);
        self.bump(); // <
        let name = self.nth_text(0);
        self.expect(TAG_NAME, "a tag name")?;
        if name == "case" && !matches!(self.nth(0), R_ANGLE | SLASH_R_ANGLE) {
            self.start(CASE_PATTERN);
            self.pattern()?;
            self.finish();
        }
        let mut seen: Vec<&str> = Vec::new();
        while self.at(ATTR_NAME) {
            let attr = self.nth_text(0);
            if seen.contains(&attr) {
                return self.err(format!("duplicate attribute `{attr}`"));
            }
            seen.push(attr);
            self.start(ATTR);
            self.bump();
            if self.at(EQ) {
                self.bump();
                match self.nth(0) {
                    STRING => self.bump(),
                    L_BRACE => self.interp()?,
                    _ => {
                        return self.err(format!(
                            "expected a quoted value or `{{expr}}` for `{attr}`, found {}",
                            self.found()
                        ));
                    }
                }
            }
            self.finish();
        }
        if is_root && !seen.contains(&"version") {
            return self.err("the `<weft>` root needs a `version` attribute");
        }
        match self.nth(0) {
            SLASH_R_ANGLE => {
                self.bump();
                self.finish();
                return Ok(());
            }
            R_ANGLE => self.bump(),
            _ => return self.err(format!("expected `>` or `/>`, found {}", self.found())),
        }
        if RAW_TAGS.contains(&name) {
            self.raw_block(name)?;
        }
        loop {
            match self.nth(0) {
                L_ANGLE_SLASH => break,
                TEXT => self.bump(),
                L_ANGLE => self.element(false)?,
                L_BRACE => self.interp()?,
                EOF => {
                    return Err(SyntaxError::new(
                        self.src,
                        open,
                        format!("unclosed `<{name}>`"),
                    ));
                }
                _ => return self.err(format!("unexpected {} in markup", self.found())),
            }
        }
        let close_at = self.offset();
        self.start(CLOSE_TAG);
        self.bump(); // </
        let close = self.nth_text(0);
        if close != name {
            let line = SyntaxError::new(self.src, open, "").line;
            return Err(SyntaxError::new(
                self.src,
                close_at,
                format!(
                    "expected `</{name}>` to close the `<{name}>` on line {line}, found `</{close}>`"
                ),
            ));
        }
        self.bump();
        self.expect(R_ANGLE, "`>`")?;
        self.finish();
        self.finish();
        Ok(())
    }

    fn interp(&mut self) -> PResult {
        self.start(INTERP);
        self.bump();
        if self.at(R_BRACE) {
            return self.err("expected an expression inside `{}`");
        }
        self.expr()?;
        self.expect(R_BRACE, "`}`")?;
        self.finish();
        Ok(())
    }

    fn at_block_end(&self) -> bool {
        matches!(self.nth(0), L_ANGLE_SLASH | EOF)
    }

    fn raw_block(&mut self, tag: &str) -> PResult {
        let kind = match tag {
            "props" | "state" | "derived" | "uses" => FIELD_LIST,
            "events" => EVENT_LIST,
            "actions" => ACTION_LIST,
            "subscriptions" => SUBSCRIPTION_LIST,
            "shortcuts" => SHORTCUT_LIST,
            "routes" => ROUTE_LIST,
            "persist" => PERSIST_LIST,
            "migrate" => MIGRATE_BLOCK,
            "meta" => META_LIST,
            "theme" => THEME_LIST,
            "style" => STYLE_SHEET,
            "tests" => TEST_BLOCK,
            _ => SCRIPT_BLOCK,
        };
        self.start(kind);
        while !self.at_block_end() {
            match kind {
                FIELD_LIST => self.field()?,
                EVENT_LIST => self.event_decl()?,
                ACTION_LIST => self.action()?,
                SUBSCRIPTION_LIST => self.subscription()?,
                SHORTCUT_LIST => self.shortcut()?,
                ROUTE_LIST => self.route()?,
                PERSIST_LIST => self.persist_item()?,
                MIGRATE_BLOCK => self.stmt()?,
                META_LIST => self.meta_entry()?,
                THEME_LIST => self.theme_entry()?,
                STYLE_SHEET => self.style_item()?,
                TEST_BLOCK => self.test_item()?,
                _ => self.script_item()?,
            }
            if matches!(self.nth(0), COMMA | SEMI) && kind != STYLE_SHEET {
                self.bump();
            }
        }
        self.finish();
        Ok(())
    }

    // ----- Raw block items -----

    fn field(&mut self) -> PResult {
        self.start(FIELD);
        self.expect(IDENT, "a field name")?;
        self.expect(COLON, "`:` and a type")?;
        self.ty()?;
        if self.at(EQ) {
            self.bump();
            self.expr()?;
        }
        self.finish();
        Ok(())
    }

    fn event_decl(&mut self) -> PResult {
        self.start(EVENT_DECL);
        self.expect(IDENT, "an event name")?;
        if self.at(L_PAREN) {
            self.param_list()?;
        }
        self.finish();
        Ok(())
    }

    fn action(&mut self) -> PResult {
        self.start(ACTION);
        if self.at(AT_NAME) {
            self.bump();
        } else {
            self.expect(IDENT, "an action name")?;
        }
        if self.at(L_PAREN) {
            self.param_list()?;
        }
        self.expect(FAT_ARROW, "`=>`")?;
        if self.at(L_BRACE) {
            self.block()?;
        } else {
            self.stmt()?;
        }
        self.finish();
        Ok(())
    }

    fn subscription(&mut self) -> PResult {
        if self.at_word("if") {
            self.start(SUBSCRIPTION_IF);
            self.bump();
            self.expr()?;
            self.sub_block()?;
            if self.at_word("else") {
                self.bump();
                self.sub_block()?;
            }
            self.finish();
        } else {
            self.start(SUBSCRIPTION);
            self.expr()?;
            self.finish();
        }
        Ok(())
    }

    fn sub_block(&mut self) -> PResult {
        self.start(BLOCK);
        self.expect(L_BRACE, "`{`")?;
        while !self.at(R_BRACE) {
            if self.at_block_end() {
                return self.err("expected `}`");
            }
            self.subscription()?;
            if matches!(self.nth(0), COMMA | SEMI) {
                self.bump();
            }
        }
        self.bump();
        self.finish();
        Ok(())
    }

    fn shortcut(&mut self) -> PResult {
        self.start(SHORTCUT);
        if self.at_word("global") && self.nth(1) != THIN_ARROW {
            self.bump();
        }
        self.start(CHORD);
        if self.at(THIN_ARROW) {
            return self.err("expected a key chord");
        }
        let mut first = true;
        while !self.at(THIN_ARROW) {
            if self.at_block_end() || (!first && self.nl_before(0)) {
                return self.err("expected `->` after the key chord");
            }
            self.bump();
            first = false;
        }
        self.finish();
        self.bump();
        self.msg_expr()?;
        self.finish();
        Ok(())
    }

    fn route(&mut self) -> PResult {
        self.start(ROUTE);
        if self.at(STRING) || self.at_word("_") {
            self.bump();
        } else {
            return self.err(format!(
                "expected a route pattern string or `_`, found {}",
                self.found()
            ));
        }
        self.expect(THIN_ARROW, "`->`")?;
        self.expect(IDENT, "a component name")?;
        if self.at(L_PAREN) {
            self.param_list()?;
        }
        self.finish();
        Ok(())
    }

    fn persist_item(&mut self) -> PResult {
        self.start(PERSIST_ITEM);
        self.expect(IDENT, "a persistence option")?;
        if self.at(COLON) {
            self.bump();
            self.expr()?;
        }
        self.finish();
        Ok(())
    }

    fn meta_entry(&mut self) -> PResult {
        self.start(META_ENTRY);
        self.expect(IDENT, "a metadata key")?;
        self.expect(COLON, "`:`")?;
        self.expr()?;
        self.finish();
        Ok(())
    }

    fn theme_entry(&mut self) -> PResult {
        self.start(THEME_ENTRY);
        self.start(TOKEN_PATH);
        self.expect(IDENT, "a token name")?;
        while self.at(DOT) {
            self.bump();
            if matches!(self.nth(0), IDENT | NUMBER) {
                self.bump();
            } else {
                return self.err("expected a token name segment after `.`");
            }
        }
        self.finish();
        self.expect(COLON, "`:`")?;
        self.start(STYLE_VALUE);
        let mut depth = 0i32;
        let mut empty = true;
        loop {
            let k = self.nth(0);
            if self.at_block_end()
                || (depth == 0 && k == SEMI)
                || (depth == 0 && !empty && self.nl_before(0))
            {
                break;
            }
            if k.is_open() {
                depth += 1;
            } else if k.is_close() {
                depth -= 1;
            }
            self.bump();
            empty = false;
        }
        if empty {
            return self.err("expected a token value");
        }
        self.finish();
        self.finish();
        Ok(())
    }

    fn test_item(&mut self) -> PResult {
        if !(self.at_word("test") || self.at_word("property")) {
            return self.err(format!(
                "expected `test` or `property`, found {}",
                self.found()
            ));
        }
        self.start(TEST_ITEM);
        self.bump();
        self.expect(STRING, "a test name")?;
        self.start(BLOCK);
        self.expect(L_BRACE, "`{`")?;
        while !self.at(R_BRACE) {
            if self.at_block_end() {
                return self.err("expected `}` to end the test");
            }
            self.test_stmt()?;
            if self.at(SEMI) {
                self.bump();
            }
        }
        self.bump();
        self.finish();
        self.finish();
        Ok(())
    }

    fn test_stmt(&mut self) -> PResult {
        if self.at_word("let") {
            return self.stmt();
        }
        self.start(TEST_STMT);
        match self.nth_text(0) {
            "given" => {
                self.bump();
                if !(self.at_word("props") || self.at_word("state")) {
                    return self.err("expected `props` or `state` after `given`");
                }
                self.bump();
                self.expr()?;
            }
            "send" | "expect" | "render" | "click" | "press" | "advance" => {
                self.bump();
                self.expr()?;
            }
            "resolve" => {
                self.bump();
                self.expect(IDENT, "a command name")?;
                if self.at_word("with") {
                    self.bump();
                    self.expr()?;
                }
            }
            "forall" => {
                self.bump();
                self.expect(IDENT, "a variable name")?;
                self.expect(COLON, "`:`")?;
                self.ty()?;
                self.expect_word("in")?;
                self.expr()?;
            }
            _ => {
                return self.err(format!(
                    "expected a test step (given, send, expect, render, click, press, resolve, advance, forall), found {}",
                    self.found()
                ));
            }
        }
        self.finish();
        Ok(())
    }

    fn script_item(&mut self) -> PResult {
        match self.nth_text(0) {
            "type" if self.at(IDENT) => self.type_def(),
            "fn" if self.at(IDENT) => self.fn_def(),
            _ => self.err(format!("expected `type` or `fn`, found {}", self.found())),
        }
    }

    // ----- Weft Script: items -----

    fn type_def(&mut self) -> PResult {
        self.start(TYPE_DEF);
        self.bump();
        self.expect(IDENT, "a type name")?;
        if self.at(LT) {
            self.type_params()?;
        }
        self.expect(EQ, "`=`")?;
        self.ty()?;
        self.finish();
        Ok(())
    }

    fn type_params(&mut self) -> PResult {
        self.start(TYPE_PARAMS);
        self.bump();
        loop {
            self.expect(IDENT, "a type parameter")?;
            if self.at(COMMA) {
                self.bump();
            } else {
                break;
            }
        }
        self.expect(GT, "`>`")?;
        self.finish();
        Ok(())
    }

    fn fn_def(&mut self) -> PResult {
        self.start(FN_DEF);
        self.bump();
        self.expect(IDENT, "a function name")?;
        if self.at(LT) {
            self.type_params()?;
        }
        self.param_list()?;
        if self.at(COLON) {
            self.bump();
            self.ty()?;
        }
        match self.nth(0) {
            FAT_ARROW | EQ => {
                self.bump();
                self.expr()?;
            }
            L_BRACE => self.block()?,
            _ => {
                return self.err(format!(
                    "expected `=>`, `=` or a block for the function body, found {}",
                    self.found()
                ));
            }
        }
        self.finish();
        Ok(())
    }

    fn param_list(&mut self) -> PResult {
        self.start(PARAM_LIST);
        self.expect(L_PAREN, "`(`")?;
        while !self.at(R_PAREN) {
            self.start(PARAM);
            self.expect(IDENT, "a parameter name")?;
            if self.at(COLON) {
                self.bump();
                self.ty()?;
            }
            if self.at(EQ) {
                self.bump();
                self.expr()?;
            }
            self.finish();
            if self.at(COMMA) {
                self.bump();
            } else {
                break;
            }
        }
        self.expect(R_PAREN, "`)`")?;
        self.finish();
        Ok(())
    }

    // ----- Weft Script: types -----

    fn ty(&mut self) -> PResult {
        let cp = self.checkpoint();
        self.type_member()?;
        if self.at(PIPE) {
            self.start_at(cp, UNION_TYPE);
            while self.at(PIPE) {
                self.bump();
                self.type_member()?;
            }
            self.finish();
        }
        Ok(())
    }

    fn type_member(&mut self) -> PResult {
        if self.at(IDENT) && self.nth(1) == L_PAREN {
            self.start(VARIANT);
            self.bump();
            self.bump();
            while !self.at(R_PAREN) {
                self.ty()?;
                if self.at(COMMA) {
                    self.bump();
                } else {
                    break;
                }
            }
            self.expect(R_PAREN, "`)`")?;
            self.finish();
            return Ok(());
        }
        let cp = self.checkpoint();
        self.type_atom()?;
        loop {
            if self.at(L_BRACK) && self.nth(1) == R_BRACK {
                self.start_at(cp, ARRAY_TYPE);
                self.bump();
                self.bump();
                self.finish();
            } else if self.at(QUESTION) {
                self.start_at(cp, OPTIONAL_TYPE);
                self.bump();
                self.finish();
            } else {
                break;
            }
        }
        Ok(())
    }

    fn type_atom(&mut self) -> PResult {
        match self.nth(0) {
            IDENT => {
                self.start(NAME_TYPE);
                self.bump();
                while self.at(DOT) && self.nth(1) == IDENT {
                    self.bump();
                    self.bump();
                }
                if self.at(LT) {
                    self.type_args()?;
                }
                self.finish();
            }
            L_BRACE => {
                self.start(RECORD_TYPE);
                self.bump();
                while !self.at(R_BRACE) {
                    self.start(FIELD_TYPE);
                    self.expect(IDENT, "a field name")?;
                    if self.at(QUESTION) {
                        self.bump();
                    }
                    self.expect(COLON, "`:`")?;
                    self.ty()?;
                    self.finish();
                    if self.at(COMMA) {
                        self.bump();
                    } else {
                        break;
                    }
                }
                self.expect(R_BRACE, "`}`")?;
                self.finish();
            }
            L_PAREN => {
                self.start(PAREN_TYPE);
                self.bump();
                self.ty()?;
                self.expect(R_PAREN, "`)`")?;
                self.finish();
            }
            _ => return self.err(format!("expected a type, found {}", self.found())),
        }
        Ok(())
    }

    fn type_args(&mut self) -> PResult {
        self.start(TYPE_ARGS);
        self.bump();
        loop {
            self.ty()?;
            if self.at(COMMA) {
                self.bump();
            } else {
                break;
            }
        }
        self.expect(GT, "`>`")?;
        self.finish();
        Ok(())
    }

    /// Whether a `<` at the cursor opens type arguments for a call, as in `http.get<T>(url)`.
    fn looks_like_type_args(&self) -> bool {
        let mut depth = 0;
        let mut n = 0;
        loop {
            match self.nth(n) {
                LT => depth += 1,
                GT => {
                    depth -= 1;
                    if depth == 0 {
                        return self.nth(n + 1) == L_PAREN;
                    }
                }
                IDENT | COMMA | L_BRACK | R_BRACK | QUESTION | DOT => {}
                _ => return false,
            }
            n += 1;
        }
    }

    // ----- Weft Script: statements -----

    fn block(&mut self) -> PResult {
        self.start(BLOCK);
        self.expect(L_BRACE, "`{`")?;
        while !self.at(R_BRACE) {
            if self.at_block_end() {
                return self.err("expected `}`");
            }
            self.stmt()?;
            if self.at(SEMI) {
                self.bump();
            }
        }
        self.bump();
        self.finish();
        Ok(())
    }

    fn stmt(&mut self) -> PResult {
        if self.at(IDENT) {
            match self.nth_text(0) {
                "let" => {
                    let kind = if self.nth(2) == L_ARROW {
                        BIND_STMT
                    } else {
                        LET_STMT
                    };
                    self.start(kind);
                    self.bump();
                    self.expect(IDENT, "a name")?;
                    if kind == LET_STMT && self.at(COLON) {
                        self.bump();
                        self.ty()?;
                    }
                    if kind == BIND_STMT {
                        self.bump();
                    } else {
                        self.expect(EQ, "`=`")?;
                    }
                    self.expr()?;
                    self.finish();
                    return Ok(());
                }
                "do" => return self.keyword_stmt(DO_STMT),
                "reply" => return self.keyword_stmt(REPLY_STMT),
                "emit" => {
                    self.start(EMIT_STMT);
                    self.bump();
                    self.expect(IDENT, "an event name")?;
                    if self.at(L_PAREN) {
                        self.arg_list()?;
                    }
                    self.finish();
                    return Ok(());
                }
                "cancel" => {
                    self.start(CANCEL_STMT);
                    self.bump();
                    self.expect(IDENT, "a command name")?;
                    self.finish();
                    return Ok(());
                }
                "return" => {
                    self.start(RETURN_STMT);
                    self.bump();
                    if !self.at(R_BRACE) && !self.nl_before(0) {
                        self.expr()?;
                    }
                    self.finish();
                    return Ok(());
                }
                _ => {}
            }
        }
        let cp = self.checkpoint();
        self.expr()?;
        if matches!(
            self.nth(0),
            EQ | PLUS_EQ | MINUS_EQ | STAR_EQ | SLASH_EQ | CONCAT_EQ
        ) {
            self.start_at(cp, ASSIGN_STMT);
            self.bump();
            self.expr()?;
        } else {
            self.start_at(cp, EXPR_STMT);
        }
        self.finish();
        Ok(())
    }

    fn keyword_stmt(&mut self, kind: SyntaxKind) -> PResult {
        self.start(kind);
        self.bump();
        self.expr()?;
        self.finish();
        Ok(())
    }

    // ----- Weft Script: expressions -----

    /// An expression, optionally followed by a command binding: `-> msg` and `as name policy`.
    fn expr(&mut self) -> PResult {
        let cp = self.checkpoint();
        self.bin(0)?;
        let as_follows = self.at_word("as") && !self.nl_before(0);
        if self.at(THIN_ARROW) || as_follows {
            self.start_at(cp, CMD_EXPR);
            if self.at(THIN_ARROW) {
                self.bump();
                self.msg_expr()?;
            }
            if self.at_word("as") && !self.nl_before(0) {
                self.start(CMD_NAME);
                self.bump();
                self.expect(IDENT, "a command name")?;
                if self.at(IDENT) && POLICIES.contains(&self.nth_text(0)) && !self.nl_before(0) {
                    self.bump();
                }
                self.finish();
            }
            self.finish();
        }
        Ok(())
    }

    fn msg_expr(&mut self) -> PResult {
        if !matches!(self.nth(0), IDENT | AT_NAME) {
            return self.err(format!("expected a message, found {}", self.found()));
        }
        self.postfix()
    }

    fn bin(&mut self, min: u8) -> PResult {
        let cp = self.checkpoint();
        if matches!(self.nth(0), MINUS | BANG) {
            self.start(PREFIX_EXPR);
            self.bump();
            self.bin(17)?;
            self.finish();
        } else {
            self.postfix()?;
        }
        loop {
            let (l, r) = match self.nth(0) {
                PIPE_GT => (1, 2),
                PIPE2 => (3, 4),
                AMP2 => (5, 6),
                EQ2 | NEQ => (7, 8),
                LT | GT | LTE | GTE => (9, 10),
                DOT2 => (11, 12),
                PLUS | MINUS => (13, 14),
                STAR | SLASH | PERCENT => (15, 16),
                _ => break,
            };
            if l < min {
                break;
            }
            self.start_at(cp, BIN_EXPR);
            self.bump();
            self.bin(r)?;
            self.finish();
        }
        Ok(())
    }

    fn postfix(&mut self) -> PResult {
        let cp = self.checkpoint();
        self.primary()?;
        loop {
            match self.nth(0) {
                DOT => {
                    self.start_at(cp, FIELD_EXPR);
                    self.bump();
                    if matches!(self.nth(0), IDENT | NUMBER) {
                        self.bump();
                    } else {
                        return self.err(format!("expected a field name, found {}", self.found()));
                    }
                    self.finish();
                }
                L_PAREN if !self.nl_before(0) => {
                    self.start_at(cp, CALL_EXPR);
                    self.arg_list()?;
                    self.finish();
                }
                L_BRACK if !self.nl_before(0) => {
                    self.start_at(cp, INDEX_EXPR);
                    self.bump();
                    self.expr()?;
                    self.expect(R_BRACK, "`]`")?;
                    self.finish();
                }
                QUESTION => {
                    self.start_at(cp, TRY_EXPR);
                    self.bump();
                    self.finish();
                }
                LT if self.looks_like_type_args() => {
                    self.start_at(cp, GENERIC_EXPR);
                    self.type_args()?;
                    self.finish();
                }
                _ => break,
            }
        }
        Ok(())
    }

    fn arg_list(&mut self) -> PResult {
        self.start(ARG_LIST);
        self.bump();
        while !self.at(R_PAREN) {
            if self.at(IDENT) && self.nth(1) == COLON {
                self.start(NAMED_ARG);
                self.bump();
                self.bump();
                self.expr()?;
                self.finish();
            } else {
                self.expr()?;
            }
            if self.at(COMMA) {
                self.bump();
            } else {
                break;
            }
        }
        self.expect(R_PAREN, "`)` or `,`")?;
        self.finish();
        Ok(())
    }

    fn paren_is_lambda(&self) -> bool {
        let mut depth = 0;
        let mut n = 0;
        loop {
            match self.nth(n) {
                L_PAREN | L_BRACK | L_BRACE | HASH_BRACE => depth += 1,
                R_PAREN | R_BRACK | R_BRACE => {
                    depth -= 1;
                    if depth == 0 {
                        return self.nth(n + 1) == FAT_ARROW;
                    }
                }
                EOF | L_ANGLE_SLASH => return false,
                _ => {}
            }
            n += 1;
        }
    }

    fn primary(&mut self) -> PResult {
        match self.nth(0) {
            NUMBER | STRING | DATE => {
                self.start(LITERAL);
                self.bump();
                self.finish();
            }
            IDENT => match self.nth_text(0) {
                "true" | "false" | "none" => {
                    self.start(LITERAL);
                    self.bump();
                    self.finish();
                }
                "if" => self.if_expr()?,
                "match" => self.match_expr()?,
                _ if self.nth(1) == FAT_ARROW => {
                    self.start(LAMBDA);
                    self.start(LAMBDA_PARAMS);
                    self.bump();
                    self.finish();
                    self.bump();
                    self.expr()?;
                    self.finish();
                }
                _ => {
                    self.start(NAME_REF);
                    self.bump();
                    self.finish();
                }
            },
            AT_NAME => {
                self.start(NAME_REF);
                self.bump();
                self.finish();
            }
            L_PAREN if self.paren_is_lambda() => {
                self.start(LAMBDA);
                self.start(LAMBDA_PARAMS);
                self.bump();
                while !self.at(R_PAREN) {
                    self.start(PARAM);
                    self.expect(IDENT, "a parameter name")?;
                    if self.at(COLON) {
                        self.bump();
                        self.ty()?;
                    }
                    self.finish();
                    if self.at(COMMA) {
                        self.bump();
                    } else {
                        break;
                    }
                }
                self.expect(R_PAREN, "`)`")?;
                self.finish();
                self.bump();
                self.expr()?;
                self.finish();
            }
            L_PAREN => {
                self.start(PAREN_EXPR);
                self.bump();
                self.expr()?;
                self.expect(R_PAREN, "`)`")?;
                self.finish();
            }
            L_BRACK => {
                self.start(LIST_EXPR);
                self.bump();
                while !self.at(R_BRACK) {
                    self.list_element()?;
                    if self.at(COMMA) {
                        self.bump();
                    } else {
                        break;
                    }
                }
                self.expect(R_BRACK, "`]` or `,`")?;
                self.finish();
            }
            L_BRACE => {
                self.start(RECORD_EXPR);
                self.bump();
                while !self.at(R_BRACE) {
                    if self.at(DOT3) {
                        self.spread()?;
                    } else {
                        self.start(RECORD_FIELD);
                        self.expect(IDENT, "a field name")?;
                        if self.at(COLON) {
                            self.bump();
                            self.expr()?;
                        }
                        self.finish();
                    }
                    if self.at(COMMA) {
                        self.bump();
                    } else {
                        break;
                    }
                }
                self.expect(R_BRACE, "`}` or `,`")?;
                self.finish();
            }
            HASH_BRACE => {
                self.start(MAP_EXPR);
                self.bump();
                while !self.at(R_BRACE) {
                    self.start(MAP_ENTRY);
                    self.expr()?;
                    self.expect(COLON, "`:`")?;
                    self.expr()?;
                    self.finish();
                    if self.at(COMMA) {
                        self.bump();
                    } else {
                        break;
                    }
                }
                self.expect(R_BRACE, "`}` or `,`")?;
                self.finish();
            }
            L_ANGLE => self.element(false)?,
            _ => return self.err(format!("expected an expression, found {}", self.found())),
        }
        Ok(())
    }

    fn list_element(&mut self) -> PResult {
        if self.at(DOT3) {
            self.spread()
        } else {
            self.expr()
        }
    }

    fn spread(&mut self) -> PResult {
        self.start(SPREAD);
        self.bump();
        self.bin(0)?;
        self.finish();
        Ok(())
    }

    fn if_expr(&mut self) -> PResult {
        self.start(IF_EXPR);
        self.bump();
        self.expr()?;
        self.block()?;
        if self.at_word("else") {
            self.bump();
            if self.at_word("if") {
                self.if_expr()?;
            } else {
                self.block()?;
            }
        }
        self.finish();
        Ok(())
    }

    fn match_expr(&mut self) -> PResult {
        self.start(MATCH_EXPR);
        self.bump();
        self.expr()?;
        self.expect(L_BRACE, "`{`")?;
        while !self.at(R_BRACE) {
            if self.at_block_end() {
                return self.err("expected `}` to end the match");
            }
            self.start(MATCH_ARM);
            self.pattern()?;
            if self.at_word("if") {
                self.start(GUARD);
                self.bump();
                self.expr()?;
                self.finish();
            }
            self.expect(FAT_ARROW, "`=>`")?;
            self.expr()?;
            self.finish();
            if self.at(COMMA) {
                self.bump();
            }
        }
        self.bump();
        self.finish();
        Ok(())
    }

    // ----- Patterns -----

    fn pattern(&mut self) -> PResult {
        match self.nth(0) {
            IDENT if self.nth_text(0) == "_" => {
                self.start(WILDCARD_PAT);
                self.bump();
                self.finish();
            }
            IDENT if matches!(self.nth_text(0), "true" | "false" | "none") => {
                self.start(LITERAL_PAT);
                self.bump();
                self.finish();
            }
            NUMBER | STRING | DATE => {
                self.start(LITERAL_PAT);
                self.bump();
                self.finish();
            }
            MINUS if self.nth(1) == NUMBER => {
                self.start(LITERAL_PAT);
                self.bump();
                self.bump();
                self.finish();
            }
            IDENT => {
                let upper = self
                    .nth_text(0)
                    .starts_with(|c: char| c.is_ascii_uppercase());
                if upper || self.nth(1) == L_PAREN {
                    self.start(CTOR_PAT);
                    self.bump();
                    while self.at(DOT) && self.nth(1) == IDENT {
                        self.bump();
                        self.bump();
                    }
                    if self.at(L_PAREN) {
                        self.bump();
                        while !self.at(R_PAREN) {
                            self.pattern()?;
                            if self.at(COMMA) {
                                self.bump();
                            } else {
                                break;
                            }
                        }
                        self.expect(R_PAREN, "`)`")?;
                    }
                    self.finish();
                } else {
                    self.start(BIND_PAT);
                    self.bump();
                    self.finish();
                }
            }
            L_BRACK => {
                self.start(LIST_PAT);
                self.bump();
                while !self.at(R_BRACK) {
                    if self.at(DOT3) {
                        self.start(REST_PAT);
                        self.bump();
                        if self.at(IDENT) {
                            self.bump();
                        }
                        self.finish();
                    } else {
                        self.pattern()?;
                    }
                    if self.at(COMMA) {
                        self.bump();
                    } else {
                        break;
                    }
                }
                self.expect(R_BRACK, "`]`")?;
                self.finish();
            }
            L_BRACE => {
                self.start(RECORD_PAT);
                self.bump();
                while !self.at(R_BRACE) {
                    if self.at(DOT3) {
                        self.start(REST_PAT);
                        self.bump();
                        self.finish();
                    } else {
                        self.start(RECORD_PAT_FIELD);
                        self.expect(IDENT, "a field name")?;
                        if self.at(COLON) {
                            self.bump();
                            self.pattern()?;
                        }
                        self.finish();
                    }
                    if self.at(COMMA) {
                        self.bump();
                    } else {
                        break;
                    }
                }
                self.expect(R_BRACE, "`}`")?;
                self.finish();
            }
            _ => return self.err(format!("expected a pattern, found {}", self.found())),
        }
        Ok(())
    }

    // ----- Styles -----

    fn style_item(&mut self) -> PResult {
        if self.at(AT_KEYWORD) {
            self.start(AT_RULE);
            self.bump();
            self.start(AT_PRELUDE);
            while !matches!(self.nth(0), L_BRACE | SEMI) {
                if self.at_block_end() || self.at(R_BRACE) {
                    return self.err("expected `{` or `;` after the at-rule");
                }
                self.bump();
            }
            self.finish();
            if self.at(L_BRACE) {
                self.style_block()?;
            } else {
                self.bump();
            }
            self.finish();
            return Ok(());
        }
        if self.style_rule_ahead() {
            self.start(RULE);
            self.start(SELECTOR);
            while !self.at(L_BRACE) {
                self.bump();
            }
            self.finish();
            self.style_block()?;
            self.finish();
        } else {
            self.declaration()?;
        }
        Ok(())
    }

    /// Whether the next item is a rule (reaches `{` before `;` or `}`) or a declaration.
    fn style_rule_ahead(&self) -> bool {
        let mut depth = 0;
        let mut n = 0;
        loop {
            match self.nth(n) {
                L_PAREN | L_BRACK => depth += 1,
                R_PAREN | R_BRACK => depth -= 1,
                L_BRACE if depth == 0 => return true,
                SEMI | R_BRACE | L_ANGLE_SLASH | EOF if depth <= 0 => return false,
                _ => {}
            }
            n += 1;
        }
    }

    fn style_block(&mut self) -> PResult {
        self.start(STYLE_BLOCK);
        self.bump();
        while !self.at(R_BRACE) {
            if self.at_block_end() {
                return self.err("expected `}` to end the style block");
            }
            self.style_item()?;
        }
        self.bump();
        self.finish();
        Ok(())
    }

    fn declaration(&mut self) -> PResult {
        self.start(DECLARATION);
        self.start(PROPERTY);
        if !matches!(self.nth(0), IDENT | TOKEN_REF) {
            return self.err(format!("expected a property name, found {}", self.found()));
        }
        self.bump();
        self.finish();
        self.expect(COLON, "`:` after the property name")?;
        self.start(STYLE_VALUE);
        let mut depth = 0i32;
        let mut empty = true;
        loop {
            let k = self.nth(0);
            if depth == 0 && matches!(k, SEMI | R_BRACE) || self.at_block_end() {
                break;
            }
            if k.is_open() {
                depth += 1;
            } else if k.is_close() {
                depth -= 1;
            }
            self.bump();
            empty = false;
        }
        if empty {
            return self.err("expected a value");
        }
        self.finish();
        if self.at(SEMI) {
            self.bump();
        }
        self.finish();
        Ok(())
    }
}
