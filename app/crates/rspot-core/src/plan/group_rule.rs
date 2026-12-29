// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered top-level `group ... by (...)` aggregation rule.
use super::{MessageTemplate, WhereExpr};
use crate::{Severity, Symbol};

/// Secondary fact count referenced by a [`GroupRule`]'s `where` expression or message template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupCountRef {
    /// Source block name of the counted fact.
    pub source: String,

    /// Fact name counted against each group's composite key.
    pub fact: String,

    /// Key used in evaluation and template value maps (e.g. `count(Policy.Allow)`).
    pub key: String,
}

/// Integer field sum referenced by a [`GroupRule`]'s `where` expression or message template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupSumRef {
    /// Dotted field name summed across all facts in the group.
    pub field: String,

    /// Key used in evaluation and template value maps (e.g. `sum(weight)`).
    pub key: String,
}

/// Compiled `group ... by (...)` rule executed after all referenced sources finish extracting facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupRule {
    /// Interned rule identifier.
    pub id: Symbol,

    /// Diagnostic severity emitted for each violating group.
    pub severity: Severity,

    /// Source block name of the grouped target fact.
    pub target_source: String,

    /// Fact name defining the groups and representative diagnostic span.
    pub target_fact: String,

    /// Field names forming the composite grouping key.
    pub by: Vec<String>,

    /// Referenced `count(Source.Fact)` aggregates matched on `by`.
    pub counts: Vec<GroupCountRef>,

    /// Referenced `sum(field)` aggregates computed over grouped target facts.
    pub sums: Vec<GroupSumRef>,

    /// Predicate evaluated per group over keys, representative metadata, and counts.
    pub filter: WhereExpr,

    /// Compiled diagnostic message template.
    pub message: MessageTemplate,

    /// Optional compiled explanation (`why`) template.
    pub why: Option<MessageTemplate>,

    /// Optional rule tags for CLI filtering.
    pub tags: Vec<String>,
}
