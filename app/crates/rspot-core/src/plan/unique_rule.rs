// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered cross-file `unique <Fact> by (a, b)` rule inside a [`SourcePlan`](super::SourcePlan).
use super::MessageTemplate;
use crate::{Severity, Symbol, glob_match};

/// Compiled uniqueness rule checked across all extracted facts in a source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UniqueRule {
    /// Interned rule identifier.
    pub id: Symbol,

    /// Diagnostic severity emitted for each duplicate occurrence.
    pub severity: Severity,

    /// Target fact declaration name.
    pub fact_name: String,

    /// Field names forming the composite uniqueness key.
    pub keys: Vec<String>,

    /// Exclude globs skipping facts from matching file paths.
    pub excludes: Vec<String>,

    /// Compiled diagnostic message template.
    pub message: MessageTemplate,

    /// Optional compiled explanation (`why`) template.
    pub why: Option<MessageTemplate>,

    /// Optional rule tags for CLI filtering.
    pub tags: Vec<String>,
}

impl UniqueRule {
    /// Returns `true` if `path` matches any exclude glob configured on this rule.
    pub fn is_excluded(&self, path: &str) -> bool {
        self.excludes.iter().any(|pattern| glob_match(pattern, path))
    }
}
