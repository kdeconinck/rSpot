// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered `forbid` rule inside a [`SourcePlan`](super::SourcePlan).
use super::{FixSpec, InnerMatch, MessageTemplate, RuleStep, WhereExpr};
use crate::{Severity, Symbol, glob_match};

/// Rule that emits a diagnostic whenever `steps` matches in a target file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForbidRule {
    /// Interned rule identifier.
    pub id: Symbol,

    /// Diagnostic severity emitted on each match.
    pub severity: Severity,

    /// Ordered sequence of token and flat-skip steps matched by this rule.
    pub steps: Vec<RuleStep>,

    /// Optional inner sub-pattern matched inside the outer match's delimiters.
    pub inner_match: Option<InnerMatch>,

    /// Names of captures guaranteed to be bound on every match.
    pub captures: Vec<String>,

    /// Optional `where` filter expression evaluated against bound captures.
    pub filter: Option<WhereExpr>,

    /// Exclude globs skipping this rule on matching file paths.
    pub excludes: Vec<String>,

    /// Capture whose span the diagnostic points to; the whole match when `None`.
    pub report: Option<String>,

    /// Compiled diagnostic message template emitted on each match.
    pub message: MessageTemplate,

    /// Optional explanation (`why`) template.
    pub why: Option<MessageTemplate>,

    /// Optional single-edit autofix specification (`fix ...`).
    pub fix: Option<FixSpec>,

    /// Optional rule tags for CLI filtering.
    pub tags: Vec<String>,
}

impl ForbidRule {
    /// Returns `true` if `path` matches any exclude glob configured on this rule.
    pub fn is_excluded(&self, path: &str) -> bool {
        self.excludes.iter().any(|pattern| glob_match(pattern, path))
    }
}
