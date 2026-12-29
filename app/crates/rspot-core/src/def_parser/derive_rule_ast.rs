// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parsed AST nodes for top-level `derive` joins and cross-source `for each` query rules.
use super::{ComputedFieldAst, ExprAst, FactRefAst, LiteralAst};
use crate::{Severity, Span};

/// Join cardinality semantics for a `derive` rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DerivedJoinKind {
    /// Emits a derived fact for each matching `(left, right)` pair (`join`).
    Inner,

    /// Emits matching `(left, right)` pairs plus unmatched left facts (`left join`).
    Left,

    /// Computes cycle-safe transitive closure over `left` (1+ hops) following `on` edges.
    Transitive,

    /// Combines facts with matching schemas from multiple sources without deduplication.
    Union,
}

/// One equality key clause inside a `derive` rule's `on (...)` list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerivedKeyPairAst {
    /// Field name read from the left-hand fact.
    pub left: LiteralAst,

    /// Field name read from the right-hand fact.
    pub right: LiteralAst,
}

/// Top-level rule that joins two fact sets into a new derived `Source.Fact`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeriveRuleAst {
    /// Qualified output fact reference (`derive Out.Fact`).
    pub output: FactRefAst,

    /// Left-hand input fact reference (`from Left.Fact`).
    pub left: FactRefAst,

    /// Whether the join is inner (`join`) or left outer (`left join`).
    pub kind: DerivedJoinKind,

    /// Right-hand input fact reference joined against `left`.
    pub right: FactRefAst,

    /// Prefix alias for right-hand fields (defaults to `"right"` when omitted).
    pub alias: String,

    /// Span covering the alias name (or `right` reference when defaulted).
    pub alias_span: Span,

    /// Equality key clauses forming the join condition.
    pub on: Vec<DerivedKeyPairAst>,

    /// Optional maximum hop count for `transitive` derive rules (must be at least 1).
    pub max_depth: Option<u32>,

    /// Additional input fact references combined by `union` derive rules.
    pub unions: Vec<FactRefAst>,

    /// Optional boolean filter expression evaluated per joined row (`where <expr>`).
    pub filter: Option<ExprAst>,

    /// Optional derived fields computed on each emitted row (`{ name = expr }`).
    pub computed: Vec<ComputedFieldAst>,
}

/// Top-level `for each <var> in <Source>.<Fact>` rule querying extracted or derived facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryRuleAst {
    /// Severity level emitted for each matching fact.
    pub severity: Severity,

    /// Rule identifier text.
    pub id: String,

    /// Span covering the rule identifier.
    pub id_span: Span,

    /// Loop variable prefix bound to each fact instance.
    pub var: String,

    /// Target fact reference (`Source.Fact`, extracted or derived).
    pub target: FactRefAst,

    /// Optional boolean filter expression declared via `where`.
    pub filter: Option<ExprAst>,

    /// Unescaped diagnostic message template and span.
    pub message: LiteralAst,

    /// Optional unescaped explanation (`why`) template and span.
    pub why: Option<LiteralAst>,

    /// Optional rule tags declared via `tags "a", "b"`.
    pub tags: Vec<String>,
}
