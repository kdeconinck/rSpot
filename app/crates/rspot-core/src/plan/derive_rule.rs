// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered top-level `derive` join rules and cross-source `for each` query rules.
use super::{ComputedField, MessageTemplate, WhereExpr};
use crate::{DerivedJoinKind, Severity, Symbol};

/// Compiled equality key pair matching `left` field on the left fact with `right` field on the right fact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerivedKeyPair {
    /// Field name on the left-hand fact.
    pub left: String,

    /// Field name on the right-hand fact.
    pub right: String,
}

/// Compiled `derive` rule evaluated in topological order to populate derived facts in `facts_by_source`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerivedRule {
    /// Output source/namespace name.
    pub output_source: String,

    /// Output fact name.
    pub output_fact: String,

    /// Left-hand source/namespace name.
    pub left_source: String,

    /// Left-hand fact name.
    pub left_fact: String,

    /// Whether the join is inner (`join`) or left outer (`left join`).
    pub kind: DerivedJoinKind,

    /// Right-hand source/namespace name.
    pub right_source: String,

    /// Right-hand fact name.
    pub right_fact: String,

    /// Field prefix used for right-hand attributes and `<alias>.matched`.
    pub alias: String,

    /// Composite key equality clauses.
    pub on: Vec<DerivedKeyPair>,

    /// Optional maximum hop count for `transitive` derive rules (must be at least 1).
    pub max_depth: Option<u32>,

    /// Additional `(source, fact)` inputs combined by `union` derive rules.
    pub unions: Vec<(String, String)>,

    /// Optional `where` filter evaluated on each joined row.
    pub filter: Option<WhereExpr>,

    /// Optional computed fields added to each emitted derived fact.
    pub computed: Vec<ComputedField>,

    /// Unprefixed field names of the right-hand fact (used to fill defaults on unmatched `left join` rows).
    pub right_fields: Vec<String>,

    /// Complete set of field names (excluding implicit left metadata) exposed by this derived fact.
    pub fields: Vec<String>,
}

/// Compiled top-level `for each <var> in <Source>.<Fact>` rule evaluated over extracted and derived facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryRule {
    /// Interned rule identifier.
    pub id: Symbol,

    /// Diagnostic severity emitted for each matching fact.
    pub severity: Severity,

    /// Variable prefix bound to each fact instance (e.g. `"r"`).
    pub var: String,

    /// Source/namespace name of the queried fact.
    pub source: String,

    /// Fact name of the queried fact.
    pub fact: String,

    /// Optional `where` filter expression evaluated against bound fact fields.
    pub filter: Option<WhereExpr>,

    /// Compiled diagnostic message template.
    pub message: MessageTemplate,

    /// Optional compiled explanation (`why`) template.
    pub why: Option<MessageTemplate>,

    /// Optional rule tags for CLI filtering.
    pub tags: Vec<String>,
}
