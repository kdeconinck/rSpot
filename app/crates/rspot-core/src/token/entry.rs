// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Zero-copy token record referencing a source [`Span`].
use super::TokenId;
use crate::Span;

/// Single recognized token referencing its source range via [`Span`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token {
    /// Identifier of the token kind.
    pub id: TokenId,

    /// Byte-offset span of the token in the source text.
    pub span: Span,
}

impl Token {
    /// Creates a new token with the given kind identifier and span.
    pub fn new(id: TokenId, span: Span) -> Self {
        Self { id, span }
    }
}
