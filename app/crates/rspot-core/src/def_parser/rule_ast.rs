// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parsed AST node for a single rule inside a `source` block.
use super::{ExprAst, PatternItemAst};
use crate::{Severity, Span};

/// Single literal pattern token parsed inside a `forbid` sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiteralAst {
    /// Unescaped literal text.
    pub value: String,

    /// Span covering the literal token in the definition file.
    pub span: Span,
}

/// Parsed operation encoded by a rule's optional `fix` clause.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FixActionAst {
    /// Replaces `target` (or the diagnostic span when `None`) with `template`.
    Replace {
        /// Optional capture name targeted by the replacement.
        target: Option<LiteralAst>,

        /// Replacement template string and span.
        template: LiteralAst,
    },

    /// Inserts `template` immediately before `target` (or the diagnostic span when `None`).
    Before {
        /// Optional capture name targeted by the insertion.
        target: Option<LiteralAst>,

        /// Inserted template string and span.
        template: LiteralAst,
    },

    /// Inserts `template` immediately after `target` (or the diagnostic span when `None`).
    After {
        /// Optional capture name targeted by the insertion.
        target: Option<LiteralAst>,

        /// Inserted template string and span.
        template: LiteralAst,
    },

    /// Deletes `target` (or the diagnostic span when `None`).
    Delete {
        /// Optional capture name to delete.
        target: Option<LiteralAst>,
    },
}

/// Parsed representation of a rule's optional `fix` clause.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixAst {
    /// Edit operation and optional target capture / template.
    pub action: FixActionAst,

    /// Span covering the `fix` keyword.
    pub span: Span,
}

/// Parsed representation of a rule with `forbid`, `message`, and optional `where` / `excluding` / `why` / `fix`.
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

    /// Optional inner sub-pattern matched inside the outer match's delimiter group.
    pub inner_match: Option<Vec<PatternItemAst>>,

    /// Optional boolean filter expression declared via `where`.
    pub filter: Option<ExprAst>,

    /// Unescaped glob patterns excluding this rule from matching files.
    pub excludes: Vec<String>,

    /// Optional capture name (`report name`) whose span becomes the diagnostic span.
    pub report: Option<LiteralAst>,

    /// Unescaped diagnostic message template and span.
    pub message: LiteralAst,

    /// Optional unescaped explanation (`why`) template and span.
    pub why: Option<LiteralAst>,

    /// Optional single-edit autofix specification (`fix ...`).
    pub fix: Option<FixAst>,

    /// Optional rule tags declared via `tags "a", "b"`.
    pub tags: Vec<String>,
}
