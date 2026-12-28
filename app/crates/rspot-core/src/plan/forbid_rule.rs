// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered single-token `forbid` rule inside a [`SourcePlan`](super::SourcePlan).
use crate::{Severity, Symbol, TokenId};

/// Rule that emits a diagnostic whenever `token_ids` appears as a sequence in a target file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForbidRule {
    /// Interned rule identifier.
    pub id: Symbol,

    /// Diagnostic severity emitted on each match.
    pub severity: Severity,

    /// Ordered sequence of token identifiers forbidden by this rule.
    pub token_ids: Vec<TokenId>,

    /// Diagnostic message emitted on each match.
    pub message: String,
}
