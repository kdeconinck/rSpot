// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parsed AST nodes for inline pattern items inside `forbid` rules.
use super::LiteralAst;
use crate::Span;

/// Built-in token class usable inline inside a `forbid` pattern without declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinToken {
    /// Identifier (`[A-Za-z_][A-Za-z0-9_]*`).
    Ident,

    /// Unsigned integer (`[0-9]+`).
    Int,

    /// Double-quoted string literal with backslash escapes.
    Str,

    /// Whole comment matching an exception declared in `ignore comments ... except ...`.
    DocComment,

    /// Line terminator (`\r\n` or `\n`).
    Newline,

    /// Balanced parenthesized group (`(...)`).
    Parens,

    /// Balanced curly-brace group (`{...}`).
    Braces,

    /// Balanced square-bracket group (`[...]`).
    Brackets,
}

/// Single item parsed inside a `forbid` sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatternItemAst {
    /// Exact quoted literal text.
    Literal(LiteralAst),

    /// Built-in token class referenced by keyword (`ident`, `int`, `str`, `newline`).
    Builtin {
        /// Matched built-in token class.
        kind: BuiltinToken,

        /// Span covering the keyword in the definition file.
        span: Span,
    },

    /// Reference to a custom `token <name> = ...` declaration in the same source.
    Named {
        /// Referenced token name.
        name: String,

        /// Span covering the token name in the definition file.
        span: Span,
    },

    /// Flat wildcard skip (`...`) advancing to the next anchor token.
    Ellipsis {
        /// Span covering `...` in the definition file.
        span: Span,
    },

    /// Sequence of pattern items matched in order.
    Seq(Vec<PatternItemAst>),

    /// Alternation between pattern branches (`a | b`).
    Alt(Vec<PatternItemAst>),

    /// Optional pattern item matching zero or one time (`?`).
    Optional(Box<PatternItemAst>),

    /// Repeated pattern item matching zero or more times (`*`).
    ZeroOrMore(Box<PatternItemAst>),

    /// Repeated pattern item matching one or more times (`+`).
    OneOrMore(Box<PatternItemAst>),

    /// Captures the span matched by `inner` under `name` (`name:item`).
    Capture {
        /// Capture binding name.
        name: String,

        /// Span covering the capture name in the definition file.
        name_span: Span,

        /// Inner pattern item whose matched span is captured.
        inner: Box<PatternItemAst>,
    },

    /// Zero-width forward assertion (`[not] followed by item`).
    Lookahead {
        /// `true` for `not followed by`, `false` for `followed by`.
        negated: bool,

        /// Pattern checked starting at the current token position.
        inner: Box<PatternItemAst>,

        /// Span covering the assertion keyword in the definition file.
        span: Span,
    },

    /// Zero-width backward assertion (`[not] preceded by item`).
    Lookbehind {
        /// `true` for `not preceded by`, `false` for `preceded by`.
        negated: bool,

        /// Pattern checked ending immediately before the current token position.
        inner: Box<PatternItemAst>,

        /// Span covering the assertion keyword in the definition file.
        span: Span,
    },
}
