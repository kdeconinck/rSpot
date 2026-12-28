// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered `forbid` rule inside a [`SourcePlan`](super::SourcePlan).
use crate::{Severity, Symbol, TokenId, glob_match};

/// Rule that emits a diagnostic whenever `token_ids` appears as a sequence in a target file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForbidRule {
    /// Interned rule identifier.
    pub id: Symbol,

    /// Diagnostic severity emitted on each match.
    pub severity: Severity,

    /// Ordered sequence of token identifiers forbidden by this rule.
    pub token_ids: Vec<TokenId>,

    /// Exclude globs skipping this rule on matching file paths.
    pub excludes: Vec<String>,

    /// Diagnostic message emitted on each match.
    pub message: String,
}

impl ForbidRule {
    /// Returns `true` if `path` matches any exclude glob configured on this rule.
    pub fn is_excluded(&self, path: &str) -> bool {
        self.excludes.iter().any(|pattern| glob_match(pattern, path))
    }
}
