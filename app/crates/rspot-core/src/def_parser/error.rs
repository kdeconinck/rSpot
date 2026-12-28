// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Error type returned while parsing `.rspot` definition files.
use std::fmt;

use crate::{DefLexError, Span};

/// Syntax or lexical error produced while parsing a `.rspot` definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefParseError {
    /// Human-readable explanation of what went wrong.
    pub message: String,

    /// Byte-offset span in the definition text where the error occurred.
    pub span: Span,
}

impl DefParseError {
    /// Creates a new parse error with the given message and span.
    pub fn new(message: impl Into<String>, span: Span) -> Self {
        Self {
            message: message.into(),
            span,
        }
    }
}

impl From<DefLexError> for DefParseError {
    fn from(error: DefLexError) -> Self {
        let span = match error {
            DefLexError::UnexpectedChar { span, .. } | DefLexError::UnterminatedString { span } => span,
        };

        Self::new(error.to_string(), span)
    }
}

impl fmt::Display for DefParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for DefParseError {}
