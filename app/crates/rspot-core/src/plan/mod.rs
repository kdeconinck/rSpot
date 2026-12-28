// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowered execution plan types and AST-to-IR lowering.
mod comment_spec;
mod compiled;
mod error;
mod expr;
mod fact_def;
mod fact_rule;
mod forbid_rule;
mod inner_match;
mod interp_spec;
mod join_rule;
mod lower;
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

pub use error::LowerError;
pub use expr::{EvalCtx, Value, WhereExpr, apply_string_method};
pub use fact_def::{ComputedField, FactDef};
pub use fact_rule::FactRule;
pub use forbid_rule::ForbidRule;
pub use inner_match::InnerMatch;
pub use interp_spec::InterpSpec;
pub use join_rule::{JoinExemption, JoinRule};
pub use lower::{lower_join_rules, lower_source};
pub use rule_step::RuleStep;
pub use source_plan::SourcePlan;
pub use string_spec::{StringEscape, StringSpec};
pub use template::{MessageTemplate, TemplateCall, TemplatePart};
pub use token_def::TokenDef;
pub use token_expr::TokenExpr;
pub use token_pattern::TokenPattern;
pub use unique_rule::UniqueRule;
