// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Structured runtime evaluation errors for rule predicates, computed fields, and keys.
use std::fmt;

use crate::{Interner, Span, Symbol};

/// Runtime failure encountered while evaluating a rule predicate, computed field, or key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvalError {
    /// Path of the target file being evaluated.
    pub file_path: String,

    /// Byte span in `file_path` where evaluation failed.
    pub span: Span,

    /// Rule identifier when the error occurred while evaluating a named rule.
    pub rule_id: Option<Symbol>,

    /// Human-readable label for the failing target (for example, `Route.has_tag`).
    pub subject: String,

    /// Detailed reason evaluation failed.
    pub message: String,
}

impl EvalError {
    /// Creates an [`EvalError`] tied to a rule symbol.
    pub fn for_rule(file_path: String, span: Span, rule_id: Symbol, message: String) -> Self {
        Self {
            file_path,
            span,
            rule_id: Some(rule_id),
            subject: String::new(),
            message,
        }
    }

    /// Creates an [`EvalError`] tied to a named fact or computed field.
    pub fn for_subject(file_path: String, span: Span, subject: impl Into<String>, message: String) -> Self {
        Self {
            file_path,
            span,
            rule_id: None,
            subject: subject.into(),
            message,
        }
    }

    /// Resolves the best display label using `interner` when a `rule_id` is present.
    pub fn display_subject<'a>(&'a self, interner: &'a Interner) -> &'a str {
        if let Some(rule_id) = self.rule_id {
            interner.resolve(rule_id)
        } else {
            &self.subject
        }
    }
}

impl fmt::Display for EvalError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.subject.is_empty() {
            write!(formatter, "{}: {}", self.file_path, self.message)
        } else {
            write!(formatter, "{}: {}: {}", self.file_path, self.subject, self.message)
        }
    }
}
