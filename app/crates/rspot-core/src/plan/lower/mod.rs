// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowers a parsed [`SourceAst`] into an interned [`SourcePlan`].
mod expr;
mod lex_spec;
mod pattern;
mod rules;
#[cfg(test)]
mod tests;

use std::collections::{BTreeSet, HashMap};

use super::{
    DefineEnv, FixAction, FixSpec, ForbidRule, InnerMatch, LowerError, MessageTemplate, SourcePlan, TokenDef,
    TokenExpr, WhereExpr,
};

use crate::{ExprAst, FixActionAst, Interner, LiteralAst, PatternDeclAst, RuleAst, SourceAst};

use expr::collect_pattern_indices;
pub(crate) use expr::{lower_expr, reject_cross_fact_ops, reject_span_ordering};
use lex_spec::{
    lower_comments, lower_interpolations, lower_strings, lower_token_decls, validate_custom_token_overlaps,
};

use pattern::{lower_pattern_item, lower_rule_steps, lower_subpattern, validate_guaranteed_captures};
pub(crate) use rules::{check_join_key, fact_field_set};
use rules::{lower_fact_decl, lower_fact_rule, lower_unique_rule};
pub use rules::{lower_join_rules, lower_join_rules_with_defines, lower_join_rules_with_derived};

pub(super) struct LowerCtx<'a> {
    pub(super) custom_tokens: &'a HashMap<String, TokenExpr>,
    pub(super) pattern_indices: &'a HashMap<String, usize>,
    pub(super) pattern_decls: &'a [PatternDeclAst],
}

/// Lowers `ast` into a [`SourcePlan`], interning identifiers into `interner`.
pub fn lower_source(ast: &SourceAst, interner: &mut Interner) -> Result<SourcePlan, LowerError> {
    lower_source_with_defines(ast, &DefineEnv::empty(), interner)
}

/// Lowers `ast` into a [`SourcePlan`], expanding `define` calls with `defines`.
pub fn lower_source_with_defines(
    ast: &SourceAst,
    defines: &DefineEnv,
    interner: &mut Interner,
) -> Result<SourcePlan, LowerError> {
    if let Some(set_ref) = &ast.file_set
        && ast.includes.is_empty()
    {
        return Err(LowerError::new(
            format!("unknown file set '{}'", set_ref.value),
            set_ref.span,
        ));
    }

    let name = interner.intern(&ast.name);
    let comments = lower_comments(&ast.comments)?;
    let comment_exceptions = lower_comments(&ast.comment_exceptions)?;
    let strings = lower_strings(&ast.strings)?;
    let interpolations = lower_interpolations(&ast.interpolations)?;
    let custom_tokens = lower_token_decls(&ast.token_decls)?;
    let pattern_indices = collect_pattern_indices(&ast.pattern_decls, &custom_tokens)?;
    let ctx = LowerCtx {
        custom_tokens: &custom_tokens,
        pattern_indices: &pattern_indices,
        pattern_decls: &ast.pattern_decls,
    };

    let mut tokens = Vec::new();
    let patterns = lower_pattern_decls(&ast.pattern_decls, &ctx, &mut tokens)?;
    let facts = lower_fact_decls(&ast.fact_decls, &ctx, defines, &mut tokens)?;
    let rules = lower_forbid_rules(&ast.rules, &ctx, defines, &mut tokens, interner)?;
    let fact_rules = lower_source_fact_rules(&ast.fact_rules, &facts, &ctx, defines, interner)?;
    let unique_rules = lower_source_unique_rules(&ast.unique_rules, &facts, interner)?;

    validate_custom_token_overlaps(&tokens, &ast.token_decls)?;

    Ok(SourcePlan {
        name,
        file_set: ast.file_set.as_ref().map(|lit| lit.value.clone()),
        includes: ast.includes.clone(),
        excludes: ast.excludes.clone(),
        presets: ast.presets.clone(),
        comments,
        comment_exceptions,
        strings,
        interpolations,
        tokens,
        patterns,
        facts,
        rules,
        fact_rules,
        unique_rules,
    })
}

fn lower_pattern_decls(
    decls: &[PatternDeclAst],
    ctx: &LowerCtx<'_>,
    tokens: &mut Vec<TokenDef>,
) -> Result<Vec<super::RuleStep>, LowerError> {
    decls
        .iter()
        .map(|decl| lower_pattern_item(&decl.body, ctx, tokens, None))
        .collect()
}

fn lower_fact_decls(
    decls: &[crate::FactDeclAst],
    ctx: &LowerCtx<'_>,
    defines: &DefineEnv,
    tokens: &mut Vec<TokenDef>,
) -> Result<Vec<super::FactDef>, LowerError> {
    let mut facts = Vec::with_capacity(decls.len());
    let mut fact_names = BTreeSet::new();

    for decl in decls {
        if !fact_names.insert(decl.name.as_str()) {
            return Err(LowerError::new(
                format!("duplicate fact '{}'", decl.name),
                decl.name_span,
            ));
        }

        facts.push(lower_fact_decl(decl, ctx, defines, tokens)?);
    }

    Ok(facts)
}

fn lower_forbid_rules(
    rule_asts: &[RuleAst],
    ctx: &LowerCtx<'_>,
    defines: &DefineEnv,
    tokens: &mut Vec<TokenDef>,
    interner: &mut Interner,
) -> Result<Vec<ForbidRule>, LowerError> {
    rule_asts
        .iter()
        .map(|rule| lower_forbid_rule(rule, ctx, defines, tokens, interner))
        .collect()
}

fn lower_source_fact_rules(
    rule_asts: &[crate::FactRuleAst],
    facts: &[super::FactDef],
    ctx: &LowerCtx<'_>,
    defines: &DefineEnv,
    interner: &mut Interner,
) -> Result<Vec<super::FactRule>, LowerError> {
    rule_asts
        .iter()
        .map(|rule| lower_fact_rule(rule, facts, ctx, defines, interner))
        .collect()
}

fn lower_source_unique_rules(
    rule_asts: &[crate::UniqueRuleAst],
    facts: &[super::FactDef],
    interner: &mut Interner,
) -> Result<Vec<super::UniqueRule>, LowerError> {
    rule_asts
        .iter()
        .map(|rule| lower_unique_rule(rule, facts, interner))
        .collect()
}

fn lower_forbid_rule(
    rule: &RuleAst,
    ctx: &LowerCtx<'_>,
    defines: &DefineEnv,
    tokens: &mut Vec<TokenDef>,
    interner: &mut Interner,
) -> Result<ForbidRule, LowerError> {
    let mut captures = validate_guaranteed_captures(&rule.pattern, rule.id_span)?;
    let steps = lower_rule_steps(&rule.pattern, ctx, tokens, None)?;
    let inner_match = lower_inner_match(rule, ctx, &mut captures)?;
    let filter = lower_forbid_filter(rule.filter.as_ref(), &captures, ctx, defines)?;
    let report = lower_report(rule, &captures)?;
    let message = MessageTemplate::compile(&rule.message.value, &captures, rule.message.span)?;
    let why = compile_optional_why(rule.why.as_ref(), &captures)?;
    let fix = lower_fix(rule, &captures)?;

    Ok(ForbidRule {
        id: interner.intern(&rule.id),
        severity: rule.severity,
        steps,
        inner_match,
        captures: captures.into_iter().collect(),
        filter,
        excludes: rule.excludes.clone(),
        report,
        message,
        why,
        fix,
        tags: rule.tags.clone(),
    })
}

fn lower_inner_match(
    rule: &RuleAst,
    ctx: &LowerCtx<'_>,
    captures: &mut BTreeSet<String>,
) -> Result<Option<InnerMatch>, LowerError> {
    let Some(inner_items) = &rule.inner_match else {
        return Ok(None);
    };

    captures.extend(validate_guaranteed_captures(inner_items, rule.id_span)?);
    let sub = lower_subpattern(inner_items, ctx)?;

    Ok(Some(InnerMatch {
        steps: sub.steps,
        tokens: sub.tokens,
        patterns: sub.patterns,
    }))
}

fn lower_forbid_filter(
    filter: Option<&ExprAst>,
    captures: &BTreeSet<String>,
    ctx: &LowerCtx<'_>,
    defines: &DefineEnv,
) -> Result<Option<WhereExpr>, LowerError> {
    let Some(expr) = filter else {
        return Ok(None);
    };

    let expr = defines.expand_expr(expr)?;

    reject_cross_fact_ops(&expr, "a 'forbid' rule")?;

    Ok(Some(lower_expr(&expr, captures, ctx)?))
}

pub(super) fn compile_optional_why(
    why: Option<&LiteralAst>,
    allowed: &BTreeSet<String>,
) -> Result<Option<MessageTemplate>, LowerError> {
    why.map(|lit| MessageTemplate::compile(&lit.value, allowed, lit.span))
        .transpose()
}

/// Validates `report <capture>`: it must name a guaranteed capture and cannot be combined with a nested `match`.
pub(super) fn lower_report(rule: &crate::RuleAst, captures: &BTreeSet<String>) -> Result<Option<String>, LowerError> {
    let Some(report) = &rule.report else {
        return Ok(None);
    };

    if rule.inner_match.is_some() {
        return Err(LowerError::new(
            "'report' cannot be combined with a nested 'match'",
            report.span,
        ));
    }

    if !captures.contains(&report.value) {
        return Err(LowerError::new(
            format!("unknown capture '{}' in 'report'", report.value),
            report.span,
        ));
    }

    Ok(Some(report.value.clone()))
}

/// Validates and lowers `fix ...`: target captures and template placeholders must be guaranteed bound.
fn lower_fix(rule: &RuleAst, captures: &BTreeSet<String>) -> Result<Option<FixSpec>, LowerError> {
    let Some(fix) = &rule.fix else {
        return Ok(None);
    };

    let (target, action) = match &fix.action {
        FixActionAst::Replace { target, template } => {
            let compiled = MessageTemplate::compile(&template.value, captures, template.span)?;
            (target, FixAction::Replace(compiled))
        }
        FixActionAst::Before { target, template } => {
            let compiled = MessageTemplate::compile(&template.value, captures, template.span)?;
            (target, FixAction::Before(compiled))
        }
        FixActionAst::After { target, template } => {
            let compiled = MessageTemplate::compile(&template.value, captures, template.span)?;
            (target, FixAction::After(compiled))
        }
        FixActionAst::Delete { target } => (target, FixAction::Delete),
    };

    let target = target
        .as_ref()
        .map(|lit| validate_fix_target(lit, captures))
        .transpose()?;

    Ok(Some(FixSpec { target, action }))
}

fn validate_fix_target(target: &LiteralAst, captures: &BTreeSet<String>) -> Result<String, LowerError> {
    if !captures.contains(&target.value) {
        return Err(LowerError::new(
            format!("unknown capture '{}' in 'fix'", target.value),
            target.span,
        ));
    }

    Ok(target.value.clone())
}
