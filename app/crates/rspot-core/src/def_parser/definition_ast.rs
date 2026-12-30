// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Top-level AST for a complete `.rspot` definition file.

use super::{
    DefineDeclAst, DeriveRuleAst, FileSetDeclAst, GroupRuleAst, JoinRuleAst, LiteralAst, MultiTestAst, PatternDeclAst,
    QueryRuleAst, RequireAnyRuleAst, SourceAst, TestAst,
};

/// Parsed representation of a `.rspot` file containing imports, definitions, `files`, `source` blocks, and rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefinitionAst {
    /// Imported definition paths and their local string spans, in declaration order.
    pub imports: Vec<LiteralAst>,

    /// Top-level named expression declarations (`define name(...) = expr`).
    pub defines: Vec<DefineDeclAst>,

    /// Top-level named file set declarations (`files Name = "<glob>", ... [excluding ...]`).
    pub file_sets: Vec<FileSetDeclAst>,

    /// Top-level reusable pattern declarations (`pattern name = <expr>`).
    pub patterns: Vec<PatternDeclAst>,

    /// First locally declared `source` block, absent in import-only suites.
    pub source: Option<SourceAst>,

    /// Additional `source` blocks declared in the same definition file.
    pub extra_sources: Vec<SourceAst>,

    /// Top-level `derive` join rules producing derived facts.
    pub derive_rules: Vec<DeriveRuleAst>,

    /// Top-level cross-file and cross-source join rules.
    pub join_rules: Vec<JoinRuleAst>,

    /// Top-level cross-file and cross-source `group ... by (...)` aggregation rules.
    pub group_rules: Vec<GroupRuleAst>,

    /// Top-level `for each <var> in <Source>.<Fact>` rules over extracted or derived facts.
    pub query_rules: Vec<QueryRuleAst>,

    /// Top-level `require any <Source>.<Fact>` rules emitting a finding when zero instances exist.
    pub require_any_rules: Vec<RequireAnyRuleAst>,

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
