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

/// Identifies which source plan, derive rule, or definition produced a cross-file lowering error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorOrigin {
    /// Error originated in the source plan at this index.
    Source(usize),

    /// Error originated in the derive rule at this index.
    Derive(usize),

    /// Error originated in the `define` declaration at this index.
    Define(usize),

    /// Error originated in the `files` declaration at this index.
    FileSet(usize),

    /// Error originated in the top-level `pattern` declaration at this index.
    Pattern(usize),
}

/// Lowering error paired with its originating source plan or derive rule index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocatedLowerError {
    /// Underlying lowering error message and local span.
    pub error: LowerError,

    /// Originating source plan or derive rule index.
    pub origin: ErrorOrigin,
}

impl LocatedLowerError {
    /// Creates a located lowering error with the given origin and error.
    pub fn new(origin: ErrorOrigin, error: LowerError) -> Self {
        Self { error, origin }
    }
}

impl fmt::Display for LocatedLowerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.error, formatter)
    }
}

impl std::error::Error for LocatedLowerError {}
