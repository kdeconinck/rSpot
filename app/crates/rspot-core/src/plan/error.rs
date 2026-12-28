// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Error type returned while lowering a parsed definition into a [`SourcePlan`](super::SourcePlan).
use std::fmt;

use crate::Span;

/// Validation error produced while lowering a [`SourceAst`](crate::SourceAst).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LowerError {
    /// Human-readable explanation of the invalid definition construct.
    pub message: String,

    /// Byte-offset span in the definition file where the error occurred.
    pub span: Span,
}

impl LowerError {
    /// Creates a new lowering error with the given message and span.
    pub fn new(message: impl Into<String>, span: Span) -> Self {
        Self {
            message: message.into(),
            span,
        }
    }
}

impl fmt::Display for LowerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for LowerError {}
