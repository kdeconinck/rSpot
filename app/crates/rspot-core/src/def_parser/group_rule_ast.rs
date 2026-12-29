// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parsed AST node for top-level `group ... by (...)` aggregation rules.
use super::{ExprAst, FactRefAst, LiteralAst};
use crate::{Severity, Span};

/// Top-level rule that groups facts by key fields and evaluates a predicate over group counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupRuleAst {
    /// Severity level emitted for each violating group.
    pub severity: Severity,

    /// Rule identifier text.
    pub id: String,

    /// Span covering the rule identifier.
    pub id_span: Span,

    /// Fact reference defining the groups and representative diagnostic span.
    pub target: FactRefAst,

    /// Composite grouping key field names and spans.
    pub by: Vec<LiteralAst>,

    /// Predicate evaluated per group (may use `count()` and `count(Source.Fact)`).
    pub filter: ExprAst,

    /// Unescaped diagnostic message template and span.
    pub message: LiteralAst,

    /// Optional unescaped explanation (`why`) template and span.
    pub why: Option<LiteralAst>,

    /// Optional rule tags declared via `tags "a", "b"`.
    pub tags: Vec<String>,
}
