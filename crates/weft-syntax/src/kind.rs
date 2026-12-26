//! Syntax kinds shared by every Weft sublanguage, and the rowan language binding.

macro_rules! kinds {
    ($($name:ident),* $(,)?) => {
        /// Every token and node kind in a Weft syntax tree.
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[repr(u16)]
        pub enum SyntaxKind { $($name),* }

        impl SyntaxKind {
            const ALL: &'static [SyntaxKind] = &[$(SyntaxKind::$name),*];
        }
    };
}

kinds! {
    // Trivia
    WHITESPACE, COMMENT,

    // Markup tokens
    L_ANGLE, L_ANGLE_SLASH, R_ANGLE, SLASH_R_ANGLE, TAG_NAME, ATTR_NAME, TEXT,

    // Shared tokens
    IDENT, NUMBER, STRING, DATE, AT_NAME, AT_KEYWORD, TOKEN_REF, HASH,
    L_PAREN, R_PAREN, L_BRACK, R_BRACK, L_BRACE, R_BRACE, HASH_BRACE,
    COMMA, SEMI, COLON, COLON2, DOT, DOT2, DOT3, QUESTION,
    EQ, EQ2, NEQ, LT, GT, LTE, GTE, PLUS, MINUS, STAR, SLASH, PERCENT, BANG,
    AMP, AMP2, PIPE, PIPE2, PIPE_GT, TILDE, CARET,
    FAT_ARROW, THIN_ARROW, L_ARROW,
    PLUS_EQ, MINUS_EQ, STAR_EQ, SLASH_EQ, CONCAT_EQ,

    // Markup nodes
    ROOT, ELEMENT, ATTR, INTERP, CLOSE_TAG, CASE_PATTERN,

    // Raw block nodes
    FIELD_LIST, FIELD, EVENT_LIST, EVENT_DECL, ACTION_LIST, ACTION,
    SUBSCRIPTION_LIST, SUBSCRIPTION, SUBSCRIPTION_IF,
    SHORTCUT_LIST, SHORTCUT, CHORD, ROUTE_LIST, ROUTE,
    PERSIST_LIST, PERSIST_ITEM, MIGRATE_BLOCK, META_LIST, META_ENTRY,
    THEME_LIST, THEME_ENTRY, TOKEN_PATH, SCRIPT_BLOCK, TEST_BLOCK, TEST_ITEM, TEST_STMT,

    // Weft Script items and types
    FN_DEF, TYPE_DEF, TYPE_PARAMS, PARAM_LIST, PARAM,
    NAME_TYPE, TYPE_ARGS, ARRAY_TYPE, OPTIONAL_TYPE, RECORD_TYPE, FIELD_TYPE,
    UNION_TYPE, VARIANT, PAREN_TYPE,

    // Weft Script expressions
    LITERAL, NAME_REF, BIN_EXPR, PREFIX_EXPR, CALL_EXPR, ARG_LIST, NAMED_ARG,
    FIELD_EXPR, INDEX_EXPR, TRY_EXPR, GENERIC_EXPR, LAMBDA, LAMBDA_PARAMS, PAREN_EXPR,
    LIST_EXPR, RECORD_EXPR, RECORD_FIELD, SPREAD, MAP_EXPR, MAP_ENTRY,
    IF_EXPR, MATCH_EXPR, MATCH_ARM, GUARD, BLOCK, CMD_EXPR, CMD_NAME,

    // Weft Script statements
    ASSIGN_STMT, LET_STMT, BIND_STMT, DO_STMT, EMIT_STMT, CANCEL_STMT, REPLY_STMT,
    RETURN_STMT, EXPR_STMT,

    // Patterns
    WILDCARD_PAT, BIND_PAT, LITERAL_PAT, CTOR_PAT, RECORD_PAT, RECORD_PAT_FIELD, LIST_PAT, REST_PAT,

    // Styles
    STYLE_SHEET, RULE, SELECTOR, STYLE_BLOCK, DECLARATION, PROPERTY, STYLE_VALUE, AT_RULE, AT_PRELUDE,

    // Sentinel
    EOF,
}

impl SyntaxKind {
    /// Whitespace and comments, which carry no meaning.
    pub fn is_trivia(self) -> bool {
        matches!(self, SyntaxKind::WHITESPACE | SyntaxKind::COMMENT)
    }

    /// Opening brackets of the script and style sublanguages.
    pub fn is_open(self) -> bool {
        matches!(
            self,
            SyntaxKind::L_PAREN
                | SyntaxKind::L_BRACK
                | SyntaxKind::L_BRACE
                | SyntaxKind::HASH_BRACE
        )
    }

    /// Closing brackets of the script and style sublanguages.
    pub fn is_close(self) -> bool {
        matches!(
            self,
            SyntaxKind::R_PAREN | SyntaxKind::R_BRACK | SyntaxKind::R_BRACE
        )
    }
}

/// The rowan language tag for Weft trees.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum WeftLang {}

impl rowan::Language for WeftLang {
    type Kind = SyntaxKind;

    fn kind_from_raw(raw: rowan::SyntaxKind) -> SyntaxKind {
        SyntaxKind::ALL[raw.0 as usize]
    }

    fn kind_to_raw(kind: SyntaxKind) -> rowan::SyntaxKind {
        rowan::SyntaxKind(kind as u16)
    }
}

/// A node in a Weft syntax tree.
pub type SyntaxNode = rowan::SyntaxNode<WeftLang>;
/// A token in a Weft syntax tree.
pub type SyntaxToken = rowan::SyntaxToken<WeftLang>;
/// A node or a token.
pub type SyntaxElement = rowan::NodeOrToken<SyntaxNode, SyntaxToken>;
