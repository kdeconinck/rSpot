// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Core library for the rSpot static analysis engine.
mod def_lexer;
mod def_parser;
mod diagnostic;
mod eval;
mod glob;
mod interner;
mod lexer;
mod line_map;
mod path;
mod plan;
mod source;
mod span;
mod test_runner;
mod token;

pub use def_lexer::{DefLexError, DefToken, DefTokenKind, lex_definition};
pub use def_parser::{
    BuiltinToken, CmpOp, CommentSpecAst, ComputedFieldAst, CrossFactQueryAst, DefParseError, DefineDeclAst,
    DefinitionAst, DeriveRuleAst, DerivedJoinKind, DerivedKeyPairAst, ExprAst, FactDeclAst, FactRefAst, FactRuleAst,
    FileSetDeclAst, FixActionAst, FixAst, GroupRuleAst, InterpSpecAst, JoinExemptionAst, JoinKind, JoinRelation,
    JoinRuleAst, LiteralAst, MultiTestAst, PatternDeclAst, PatternItemAst, QuantifierKind, QueryRuleAst,
    RequireAnyRuleAst, RuleAst, SourceAst, StringMethod, StringSpecAst, TestAst, TestExpectAst, TestFileAst,
    TokenDeclAst, TokenExprAst, UniqueRuleAst, parse_definition, parse_definition_file,
};

pub use diagnostic::{Diagnostic, DiagnosticLocation, Severity, TextEdit, format_diagnostic};
pub use eval::{
    EditPassResult, EvalError, FactInstance, FixOptions, FixOutcome, FixStatus, GroupTrace, JoinTrace, JoinTraceEntry,
    MatchedStep, ParseReport, ParseTrace, RuleMatch, SourceEval, SuppressedDiagnostic, Suppression, SuppressionTarget,
    TracedFactMatch, TracedRuleMatch, UniqueBucket, apply_edits, apply_fixes_to_source, apply_fixes_to_source_with,
    collect_suppressions, evaluate_cross_plan, evaluate_cross_plan_with_liveness, evaluate_deferred_fact_rules,
    evaluate_derives, evaluate_forbid, evaluate_groups, evaluate_joins, evaluate_queries, evaluate_require_any,
    evaluate_source, evaluate_source_with_facts, evaluate_unique, extract_facts, filter_suppressed_diagnostics,
    filter_suppressed_diagnostics_detailed, parse_source, parse_source_trace, trace_groups, trace_joins, trace_unique,
};

pub use glob::{CompiledGlob, glob_excludes_subtree, glob_match, glob_may_match_dir, wildcard_match};
pub use interner::{Interner, Symbol};
pub use lexer::{
    IgnoreRules, SkippedKind, SkippedSpan, lex_literal, lex_literals, lex_literals_ignoring,
    lex_literals_with_comments, lex_literals_with_skipped, split_top_level,
};

pub use line_map::{LineCol, LineMap};
pub use path::resolve_path;
pub use plan::{
    CommentSpec, CompiledDefine, CompiledDefinition, CompiledFileSet, ComputedField, CrossEvalPlan, CrossEvalStep,
    CrossFactCtx, CrossFactQuery, DefineEnv, DefineExpansion, DefineExpansionStep, DerivedKeyPair, DerivedRule,
    ErrorOrigin, EvalCtx,
    FactDef, FactRule, FileSetEnv, FixAction, FixSpec, ForbidRule, GroupCountRef, GroupRule, GroupSumRef, InnerMatch,
    InterpSpec, JoinExemption, JoinRule, LocatedLowerError, LowerError, MessageTemplate, PatternEnv, QueryRule,
    RequireAnyRule, ResolveQuery, RuleStep, SourcePlan, StringEscape, StringSpec, TemplateArg, TemplateCall,
    TemplatePart, TokenDef, TokenExpr, TokenPattern, UniqueRule, Value, WhereExpr, collect_define_expansions,
    collect_expr_fact_refs, format_define, format_expr_ast, format_expr_ast_pretty, format_file_set,
    format_pattern_decl,
    lower_cross_fact_plan, lower_cross_fact_plan_located,
    lower_derived_rules, lower_derived_rules_located, lower_derived_rules_located_with_defines, lower_group_rules,
    lower_group_rules_with_defines, lower_group_rules_with_derived, lower_join_rules, lower_join_rules_with_defines,
    lower_join_rules_with_derived, lower_query_rules, lower_query_rules_with_defines, lower_require_any_rules,
    lower_source, lower_source_with_defines,
};

pub use source::{SourceFile, SourceId, SourceTable};
pub use span::Span;
pub use test_runner::{
    CrossSourceRules, TestFailure, TestOutcome, TestResult, run_multi_tests, run_multi_tests_with_rules, run_tests,
    run_tests_on_plans,
};

pub use token::{Token, TokenId, TokenStream};

/// Returns the crate version string.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::version;

    #[test]
    fn version_called_returns_package_version() {
        // Arrange.
        let expected = env!("CARGO_PKG_VERSION");

        // Act.
        let actual = version();

        // Assert.
        assert_eq!(actual, expected);
    }
}
