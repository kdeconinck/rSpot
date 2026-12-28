// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Error types returned while lexing `.rspot` definition files.
use std::fmt;

use crate::Span;

/// Error produced when a `.rspot` definition contains invalid lexical syntax.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DefLexError {
    /// Encountered a character that cannot start any definition token.
    UnexpectedChar {
        /// Unexpected character found in the input.
        ch: char,

        /// Byte-offset span covering `ch`.
        span: Span,
    },

    /// Reached end of input before finding the closing `"` of a string literal.
    UnterminatedString {
        /// Byte-offset span from the opening quote to end of input.
        span: Span,
    },
}

impl fmt::Display for DefLexError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedChar { ch, .. } => write!(formatter, "unexpected character '{ch}'"),
            Self::UnterminatedString { .. } => formatter.write_str("unterminated string literal"),
        }
    }
}

impl std::error::Error for DefLexError {}
