// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Pattern variants matched by registered target lexer tokens.
use super::TokenExpr;

/// Matcher definition for a [`TokenDef`](super::TokenDef) scanned by the target lexer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenPattern {
    /// Exact literal text (enforcing identifier word boundaries for alphanumeric tokens).
    Literal(String),

    /// Built-in identifier (`[A-Za-z_][A-Za-z0-9_]*`).
    Ident,

    /// Built-in unsigned integer (`[0-9]+`).
    Int,

    /// Built-in double-quoted string literal with backslash escapes.
    Str,

    /// Built-in whole comment matching an exception declared in `ignore comments ... except ...`.
    DocComment,

    /// Built-in line terminator (`\r\n` or `\n`).
    Newline,

    /// Balanced parenthesized group (`(...)`).
    Parens,

    /// Balanced curly-brace group (`{...}`).
    Braces,

    /// Balanced square-bracket group (`[...]`).
    Brackets,

    /// Custom token pattern declared via `token <name> = <expr>`.
    Custom(TokenExpr),
}

impl TokenPattern {
    /// Returns `true` if this pattern matches an exact literal string.
    pub fn is_literal(&self) -> bool {
        matches!(self, Self::Literal(_))
    }
}
