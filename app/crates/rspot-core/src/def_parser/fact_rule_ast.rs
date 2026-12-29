// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parsed AST node for a `for each <var> in <Fact>` rule inside a `source` block.
use super::{ExprAst, LiteralAst};
use crate::{Severity, Span};

/// Rule evaluated against each extracted instance of a named `fact`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactRuleAst {
    /// Severity level declared for the rule.
    pub severity: Severity,

    /// Rule identifier text.
    pub id: String,

    /// Span covering the rule identifier.
    pub id_span: Span,

    /// Loop variable name bound to each fact instance.
    pub var: String,

    /// Target fact declaration name.
    pub fact_name: String,

    /// Span covering the target fact name.
    pub fact_span: Span,

    /// Optional boolean filter expression declared via `where`.
    pub filter: Option<ExprAst>,

    /// Unescaped glob patterns excluding this rule from matching files.
    pub excludes: Vec<String>,

    /// Unescaped diagnostic message template and span.
    pub message: LiteralAst,

    /// Optional unescaped explanation (`why`) template and span.
    pub why: Option<LiteralAst>,

    /// Optional rule tags declared via `tags "a", "b"`.
    pub tags: Vec<String>,
}
