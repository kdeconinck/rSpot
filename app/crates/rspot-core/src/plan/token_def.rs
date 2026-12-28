// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered token definition inside a [`SourcePlan`](super::SourcePlan).
use super::TokenPattern;
use crate::TokenId;

/// Registered token matcher that the target lexer scans for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenDef {
    /// Identifier assigned to this token inside the source plan.
    pub id: TokenId,

    /// Literal or built-in pattern matched in target source files.
    pub pattern: TokenPattern,
}

impl TokenDef {
    /// Constructs a literal [`TokenDef`] with the given `id` and exact text.
    pub fn literal(id: TokenId, text: impl Into<String>) -> Self {
        Self {
            id,
            pattern: TokenPattern::Literal(text.into()),
        }
    }
}
