// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered execution plan types and AST-to-IR lowering.
mod comment_spec;
mod compiled;
mod defines;
mod derive_rule;
mod error;
mod expr;
mod expr_fmt;
mod expr_pretty;
mod fact_def;
mod fact_rule;
mod file_sets;
mod fix_spec;
mod forbid_rule;
mod group_rule;
mod inner_match;
mod interp_spec;
mod join_rule;
mod lower;
mod lower_cross;
mod lower_derive;
mod lower_group;
mod lower_require_any;
mod patterns;
mod require_any_rule;
mod rule_step;
mod source_plan;
mod string_spec;
mod template;
mod token_def;
mod token_expr;
mod token_pattern;
mod unique_rule;

pub use comment_spec::CommentSpec;
pub use compiled::CompiledDefinition;
pub use defines::{CompiledDefine, DefineEnv, DefineExpansion, DefineExpansionStep, collect_define_expansions};
pub use derive_rule::{DerivedKeyPair, DerivedRule, QueryRule};
pub use error::{ErrorOrigin, LocatedLowerError, LowerError};
pub use expr::{CrossFactCtx, CrossFactQuery, EvalCtx, ResolveQuery, Value, WhereExpr, apply_string_method};
pub use expr_fmt::{format_define, format_expr_ast, format_pattern_decl};
pub use expr_pretty::format_expr_ast_pretty;
pub use fact_def::{ComputedField, FactDef};
pub use fact_rule::FactRule;
pub use file_sets::{CompiledFileSet, FileSetEnv, format_file_set};
pub use fix_spec::{FixAction, FixSpec};
pub use forbid_rule::ForbidRule;
pub use group_rule::{GroupCountRef, GroupRule, GroupSumRef};
pub use inner_match::InnerMatch;
pub use interp_spec::InterpSpec;
pub use join_rule::{JoinExemption, JoinRule};
pub use lower::{
    lower_join_rules, lower_join_rules_with_defines, lower_join_rules_with_derived, lower_source,
    lower_source_with_defines,
};

pub use lower_cross::{
    CrossEvalPlan, CrossEvalStep, collect_expr_fact_refs, lower_cross_fact_plan, lower_cross_fact_plan_located,
};

pub use lower_derive::{
    lower_derived_rules, lower_derived_rules_located, lower_derived_rules_located_with_defines, lower_query_rules,
    lower_query_rules_with_defines,
};

pub use lower_group::{lower_group_rules, lower_group_rules_with_defines, lower_group_rules_with_derived};
pub use lower_require_any::lower_require_any_rules;
pub use patterns::PatternEnv;
pub use require_any_rule::RequireAnyRule;
pub use rule_step::RuleStep;
pub use source_plan::SourcePlan;
pub use string_spec::{StringEscape, StringSpec};
pub use template::{MessageTemplate, TemplateArg, TemplateCall, TemplatePart};
pub use token_def::TokenDef;
pub use token_expr::TokenExpr;
pub use token_pattern::TokenPattern;
pub use unique_rule::UniqueRule;
