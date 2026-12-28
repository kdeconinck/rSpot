// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Token kinds recognized in `.rspot` definition files.

/// Category of a lexed `.rspot` definition token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DefTokenKind {
    /// Identifier or keyword (`[A-Za-z_][A-Za-z0-9_]*`).
    Ident,

    /// Double-quoted string literal (`"..."`).
    String,

    /// Triple-quoted multiline string literal (`"""..."""`).
    TripleString,

    /// Unsigned integer literal (`[0-9]+`).
    Number,

    /// Opening curly brace (`{`).
    OpenBrace,

    /// Closing curly brace (`}`).
    CloseBrace,

    /// Comma separator (`,`).
    Comma,

    /// Range separator (`..`).
    DotDot,
}
