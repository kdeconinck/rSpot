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
mod plan;
mod source;
mod span;
mod test_runner;
mod token;

pub use def_lexer::{DefLexError, DefToken, DefTokenKind, lex_definition};
pub use def_parser::{
    BuiltinToken, CmpOp, CommentSpecAst, ComputedFieldAst, DefParseError, DefinitionAst, ExprAst, FactDeclAst,
    FactRefAst, FactRuleAst, InterpSpecAst, JoinExemptionAst, JoinKind, JoinRelation, JoinRuleAst, LiteralAst,
    MultiTestAst, PatternDeclAst, PatternItemAst, RuleAst, SourceAst, StringMethod, StringSpecAst, TestAst,
    TestExpectAst, TestFileAst, TokenDeclAst, TokenExprAst, UniqueRuleAst, parse_definition, parse_definition_file,
};
pub use diagnostic::{Diagnostic, Severity, format_diagnostic};
pub use eval::{
    EvalError, FactInstance, MatchedStep, ParseReport, RuleMatch, SourceEval, evaluate_forbid, evaluate_joins,
    evaluate_source, evaluate_source_with_facts, evaluate_unique, extract_facts, parse_source,
};
pub use glob::{glob_match, wildcard_match};
pub use interner::{Interner, Symbol};
pub use lexer::{IgnoreRules, lex_literal, lex_literals, lex_literals_ignoring, lex_literals_with_comments};
pub use line_map::{LineCol, LineMap};
pub use plan::{
    CommentSpec, CompiledDefinition, ComputedField, EvalCtx, FactDef, FactRule, ForbidRule, InnerMatch, InterpSpec,
    JoinExemption, JoinRule, LowerError, MessageTemplate, RuleStep, SourcePlan, StringEscape, StringSpec, TemplateCall,
    TemplatePart, TokenDef, TokenExpr, TokenPattern, UniqueRule, Value, WhereExpr, lower_join_rules, lower_source,
};
pub use source::{SourceFile, SourceId, SourceTable};
pub use span::Span;
pub use test_runner::{TestFailure, TestOutcome, TestResult, run_multi_tests, run_tests, run_tests_on_plans};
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
