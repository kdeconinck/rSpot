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

    /// Single-quoted character literal (`'a'`).
    Char,

    /// Triple-quoted multiline string literal (`"""..."""`).
    TripleString,

    /// Signed integer literal (`-?[0-9]+`).
    Number,

    /// Opening curly brace (`{`).
    OpenBrace,

    /// Closing curly brace (`}`).
    CloseBrace,

    /// Opening parenthesis (`(`).
    OpenParen,

    /// Closing parenthesis (`)`).
    CloseParen,

    /// Comma separator (`,`).
    Comma,

    /// Colon separator (`:`).
    Colon,

    /// Semicolon statement separator (`;`).
    Semicolon,

    /// Single dot (`.`).
    Dot,

    /// Range separator (`..`).
    DotDot,

    /// Flat wildcard skip (`...`).
    Ellipsis,

    /// Equals sign (`=`).
    Equals,

    /// Equality operator (`==`).
    EqEq,

    /// Inequality operator (`!=`).
    BangEq,

    /// Logical negation (`!`).
    Bang,

    /// Less-than operator (`<`).
    Lt,

    /// Less-than-or-equal operator (`<=`).
    LtEq,

    /// Greater-than operator (`>`).
    Gt,

    /// Greater-than-or-equal operator (`>=`).
    GtEq,

    /// Logical AND operator (`&&`).
    AndAnd,

    /// Logical OR operator (`||`).
    OrOr,

    /// Alternation bar (`|`).
    Pipe,

    /// Character class negation (`~`).
    Tilde,

    /// Optional quantifier (`?`).
    Question,

    /// Zero-or-more quantifier (`*`).
    Star,

    /// One-or-more quantifier or addition/concatenation operator (`+`).
    Plus,

    /// Subtraction operator (`-`).
    Minus,
}
