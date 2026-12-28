// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered cross-file / cross-source join rule.
use super::{MessageTemplate, WhereExpr};
use crate::{JoinKind, Severity, Symbol};

/// Compiled `unless` clause that exempts a left fact from a join rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JoinExemption {
    /// Exempts left facts for which the condition over their fields holds.
    Condition(WhereExpr),

    /// Exempts left facts that have a counterpart on `on` among the facts of `source.fact`.
    Matching {
        /// Source block name of the exempting fact.
        source: String,

        /// Exempting fact name.
        fact: String,

        /// Field names forming the composite key shared with the left fact.
        on: Vec<String>,
    },
}

/// Compiled join rule executed after all referenced sources finish extracting facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinRule {
    /// Interned rule identifier.
    pub id: Symbol,

    /// Diagnostic severity emitted for each violation.
    pub severity: Severity,

    /// Whether matching right facts are required or forbidden.
    pub kind: JoinKind,

    /// Left-hand source block name.
    pub left_source: String,

    /// Left-hand fact name.
    pub left_fact: String,

    /// Right-hand source block name.
    pub right_source: String,

    /// Right-hand fact name.
    pub right_fact: String,

    /// Field names forming the composite join key (empty for `within` joins).
    pub on: Vec<String>,

    /// `true` when a left fact matches a right fact in the same file whose span contains it.
    pub within: bool,

    /// `unless` clauses; a left fact satisfying any of them is skipped.
    pub exemptions: Vec<JoinExemption>,

    /// Compiled diagnostic message template.
    pub message: MessageTemplate,

    /// Optional compiled explanation (`why`) template.
    pub why: Option<MessageTemplate>,
}
