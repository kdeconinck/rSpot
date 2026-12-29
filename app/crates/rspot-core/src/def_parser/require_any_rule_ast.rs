// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parsed AST node for top-level `require any <Source>.<Fact>` rules.
use super::{FactRefAst, LiteralAst};
use crate::{Severity, Span};

/// Top-level rule that emits one repository-level diagnostic when a fact has zero instances.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequireAnyRuleAst {
    /// Severity level emitted when no instances exist.
    pub severity: Severity,

    /// Rule identifier text.
    pub id: String,

    /// Span covering the rule identifier.
    pub id_span: Span,

    /// Target fact reference (`Source.Fact`, extracted or derived).
    pub target: FactRefAst,

    /// Unescaped diagnostic message template and span (no fact-field placeholders allowed).
    pub message: LiteralAst,

    /// Optional unescaped explanation (`why`) template and span (no fact-field placeholders allowed).
    pub why: Option<LiteralAst>,

    /// Optional rule tags declared via `tags "a", "b"`.
    pub tags: Vec<String>,
}
