// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered `for each <var> in <Fact>` rule inside a [`SourcePlan`](super::SourcePlan).
use super::{MessageTemplate, WhereExpr};
use crate::{Severity, Symbol, glob_match};

/// Compiled rule evaluated against extracted [`FactInstance`](crate::FactInstance) records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactRule {
    /// Interned rule identifier.
    pub id: Symbol,

    /// Diagnostic severity emitted on each matching fact.
    pub severity: Severity,

    /// Variable prefix bound to each fact instance (e.g. `"r"`).
    pub var: String,

    /// Target fact declaration name (e.g. `"Route"`).
    pub fact_name: String,

    /// Optional `where` filter expression evaluated against bound fact fields.
    pub filter: Option<WhereExpr>,

    /// Exclude globs skipping this rule on matching file paths.
    pub excludes: Vec<String>,

    /// Compiled diagnostic message template.
    pub message: MessageTemplate,

    /// Optional compiled explanation (`why`) template.
    pub why: Option<MessageTemplate>,

    /// `true` when this rule must run after cross-fact computed fields are evaluated.
    pub deferred: bool,

    /// Optional rule tags for CLI filtering.
    pub tags: Vec<String>,
}

impl FactRule {
    /// Returns `true` if `path` matches any exclude glob configured on this rule.
    pub fn is_excluded(&self, path: &str) -> bool {
        self.excludes.iter().any(|pattern| glob_match(pattern, path))
    }
}
