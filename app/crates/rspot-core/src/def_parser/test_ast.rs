// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parsed AST types for inline single-file `test` blocks.
use crate::Span;

/// Expected diagnostic outcome declared on a `test` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TestExpectAst {
    /// Expects zero diagnostics to be reported.
    None,

    /// Expects a specific unlocated (repository-level) rule diagnostic with no other diagnostics.
    Rule {
        /// Expected rule identifier.
        rule_id: String,

        /// Span covering the expected rule identifier.
        rule_span: Span,
    },

    /// Expects a specific rule diagnostic at a 1-based line number.
    RuleAt {
        /// Expected rule identifier.
        rule_id: String,

        /// Span covering the expected rule identifier.
        rule_span: Span,

        /// Expected 1-based line number.
        line: u32,

        /// Span covering the line number literal.
        line_span: Span,
    },
}

/// Parsed representation of a `test "name" on <source> """...""" expect ...` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestAst {
    /// Human-readable test name.
    pub name: String,

    /// Target `source` block name referenced after `on`.
    pub source_name: String,

    /// Span covering the target source name.
    pub source_span: Span,

    /// Dedented snippet input text.
    pub input: String,

    /// Expected outcome assertion.
    pub expect: TestExpectAst,

    /// Optional expected file content after applying fixes (`fix """..."""`).
    pub expected_fix: Option<String>,
}
