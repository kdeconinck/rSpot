// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parsed AST node for a custom token expression inside a `token` declaration.
use crate::Span;

/// Recursive expression describing a custom token character class pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenExprAst {
    /// Matches a single exact character literal (`'a'`).
    Char {
        /// Unescaped character value.
        ch: char,

        /// Span covering the character literal.
        span: Span,
    },

    /// Matches an inclusive character range (`'a'..'z'`).
    Range {
        /// Inclusive lower bound character.
        start: char,

        /// Inclusive upper bound character.
        end: char,

        /// Span covering the full range expression.
        span: Span,
    },

    /// Matches an exact string literal (`"foo"`).
    Literal {
        /// Unescaped string text.
        value: String,

        /// Span covering the string literal.
        span: Span,
    },

    /// Matches any single character not matching `inner` (`~'\n'`).
    Negated {
        /// Negated character class expression.
        inner: Box<TokenExprAst>,

        /// Span covering the negation expression.
        span: Span,
    },

    /// Matches a sequence of expressions in order.
    Seq(Vec<TokenExprAst>),

    /// Matches one of several alternative expressions (`a | b`).
    Alt(Vec<TokenExprAst>),

    /// Matches `inner` zero or one time (`?`).
    Optional(Box<TokenExprAst>),

    /// Matches `inner` zero or more times (`*`).
    ZeroOrMore(Box<TokenExprAst>),

    /// Matches `inner` one or more times (`+`).
    OneOrMore(Box<TokenExprAst>),
}
