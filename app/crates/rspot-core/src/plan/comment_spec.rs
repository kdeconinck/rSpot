// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered comment skipping specification inside a [`SourcePlan`](super::SourcePlan).

/// Comment syntax skipped by the target lexer with no emitted tokens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentSpec {
    /// Line comment running from `prefix` to the next line break or EOF.
    Line {
        /// Opening marker text.
        prefix: String,
    },

    /// Block comment running from `start` through `end` (or EOF).
    Block {
        /// Opening marker text.
        start: String,

        /// Closing marker text.
        end: String,
    },
}

impl CommentSpec {
    /// Returns the opening marker text for this comment rule.
    pub fn start_marker(&self) -> &str {
        match self {
            Self::Line { prefix } => prefix,
            Self::Block { start, .. } => start,
        }
    }
}
