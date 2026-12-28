// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered string skipping specification inside a [`SourcePlan`](super::SourcePlan).

/// Escape handling strategy applied inside an ignored string literal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StringEscape {
    /// Raw string with no escape sequences (e.g. backtick literals).
    None,

    /// Backslash-escaped string where `\` skips the following character.
    Backslash,

    /// Verbatim string where doubling the closing delimiter escapes it (e.g. `""`).
    DoubledEnd,
}

/// String literal syntax skipped by the target lexer with no emitted tokens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StringSpec {
    /// Opening delimiter text.
    pub start: String,

    /// Closing delimiter text.
    pub end: String,

    /// Escape sequence rule inside the string body.
    pub escape: StringEscape,
}
