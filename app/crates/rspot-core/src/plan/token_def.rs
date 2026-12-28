// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered literal token definition inside a [`SourcePlan`](super::SourcePlan).
use crate::TokenId;

/// Registered literal token that the target lexer scans for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenDef {
    /// Identifier assigned to this token inside the source plan.
    pub id: TokenId,

    /// Exact literal text to match in target source files.
    pub literal: String,
}
