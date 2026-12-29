// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parsed AST node for a cross-file `unique <Fact> by (a, b)` rule.
use super::LiteralAst;
use crate::{Severity, Span};

/// Uniqueness constraint ensuring composite key tuples appear at most once across a source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UniqueRuleAst {
    /// Severity level declared for duplicate findings.
    pub severity: Severity,

    /// Rule identifier text.
    pub id: String,

    /// Span covering the rule identifier.
    pub id_span: Span,

    /// Target fact declaration name.
    pub fact_name: String,

    /// Span covering the target fact name.
    pub fact_span: Span,

    /// Composite key field names and spans.
    pub keys: Vec<LiteralAst>,

    /// Unescaped glob patterns excluding matching files from this rule.
    pub excludes: Vec<String>,

    /// Unescaped diagnostic message template and span.
    pub message: LiteralAst,

    /// Optional unescaped explanation (`why`) template and span.
    pub why: Option<LiteralAst>,

    /// Optional rule tags declared via `tags "a", "b"`.
    pub tags: Vec<String>,
}
