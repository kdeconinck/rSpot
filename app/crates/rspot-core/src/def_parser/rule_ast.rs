// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parsed AST node for a single rule inside a `source` block.
use super::PatternItemAst;
use crate::{Severity, Span};

/// Single literal pattern token parsed inside a `forbid` sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiteralAst {
    /// Unescaped literal text.
    pub value: String,

    /// Span covering the literal token in the definition file.
    pub span: Span,
}

/// Parsed representation of a `warn|error|info <ID> forbid <item>... [excluding "<glob>", ...] message "<text>"` rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleAst {
    /// Severity level declared for the rule.
    pub severity: Severity,

    /// Rule identifier text.
    pub id: String,

    /// Span covering the rule identifier.
    pub id_span: Span,

    /// One or more pattern items forming the forbidden token sequence.
    pub pattern: Vec<PatternItemAst>,

    /// Unescaped glob patterns excluding this rule from matching files.
    pub excludes: Vec<String>,

    /// Unescaped diagnostic message template.
    pub message: String,
}
