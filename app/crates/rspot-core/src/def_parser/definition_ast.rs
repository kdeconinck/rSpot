// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Top-level AST for a complete `.rspot` definition file.

use super::{JoinRuleAst, LiteralAst, MultiTestAst, SourceAst, TestAst};

/// Parsed representation of a `.rspot` file containing imports, `source` blocks, joins, and tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefinitionAst {
    /// Imported definition paths and their local string spans, in declaration order.
    pub imports: Vec<LiteralAst>,

    /// First locally declared `source` block, absent in import-only suites.
    pub source: Option<SourceAst>,

    /// Additional `source` blocks declared in the same definition file.
    pub extra_sources: Vec<SourceAst>,

    /// Top-level cross-file and cross-source join rules.
    pub join_rules: Vec<JoinRuleAst>,

    /// Inline single-file `test` blocks declared after the sources.
    pub tests: Vec<TestAst>,

    /// Inline multi-file `test` blocks declared after the sources.
    pub multi_tests: Vec<MultiTestAst>,
}

impl DefinitionAst {
    /// Iterates over every declared `source` block in source order.
    pub fn all_sources(&self) -> impl Iterator<Item = &SourceAst> {
        self.source.iter().chain(self.extra_sources.iter())
    }
}
