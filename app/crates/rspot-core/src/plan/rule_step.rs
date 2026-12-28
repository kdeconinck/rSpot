// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered matching step inside a [`ForbidRule`](super::ForbidRule).
use crate::TokenId;

/// Single step in a lowered [`ForbidRule`](super::ForbidRule) pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleStep {
    /// Matches a specific registered token identifier.
    Token(TokenId),

    /// Flatly skips zero or more tokens and unknown text up to the next anchor token.
    Skip,
}
