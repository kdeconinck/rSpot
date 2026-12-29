// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parser and AST types for `.rspot` rule definition files.
mod comment_spec_ast;
mod dedent;
mod define_decl_ast;
mod definition_ast;
mod derive_rule_ast;
mod error;
mod expr_ast;
mod fact_decl_ast;
mod fact_rule_ast;
mod file_set_decl_ast;
mod group_rule_ast;
#[cfg(test)]
mod import_tests;
mod interp_spec_ast;
mod join_rule_ast;
mod multi_test_ast;
mod parse;
mod pattern_decl_ast;
mod pattern_item_ast;
#[cfg(test)]
mod preset_tests;
mod presets;
mod require_any_rule_ast;
mod rule_ast;
mod source_ast;
mod string_spec_ast;
mod test_ast;
mod token_decl_ast;
mod token_expr_ast;
mod unique_rule_ast;

pub use comment_spec_ast::CommentSpecAst;
pub use define_decl_ast::DefineDeclAst;
pub use definition_ast::DefinitionAst;
pub use derive_rule_ast::{DeriveRuleAst, DerivedJoinKind, DerivedKeyPairAst, QueryRuleAst};
pub use error::DefParseError;
pub use expr_ast::{CmpOp, CrossFactQueryAst, ExprAst, QuantifierKind, StringMethod};
pub use fact_decl_ast::{ComputedFieldAst, FactDeclAst};
pub use fact_rule_ast::FactRuleAst;
pub use file_set_decl_ast::FileSetDeclAst;
pub use group_rule_ast::GroupRuleAst;
pub use interp_spec_ast::InterpSpecAst;
pub use join_rule_ast::{FactRefAst, JoinExemptionAst, JoinKind, JoinRelation, JoinRuleAst};
pub use multi_test_ast::{MultiTestAst, TestFileAst};
pub use parse::{parse_definition, parse_definition_file};
pub use pattern_decl_ast::PatternDeclAst;
pub use pattern_item_ast::{BuiltinToken, PatternItemAst};
pub use require_any_rule_ast::RequireAnyRuleAst;
pub use rule_ast::{FixActionAst, FixAst, LiteralAst, RuleAst};
pub use source_ast::SourceAst;
pub use string_spec_ast::StringSpecAst;
pub use test_ast::{TestAst, TestExpectAst};
pub use token_decl_ast::TokenDeclAst;
pub use token_expr_ast::TokenExprAst;
pub use unique_rule_ast::UniqueRuleAst;
