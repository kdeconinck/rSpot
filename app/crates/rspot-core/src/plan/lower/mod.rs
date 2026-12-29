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
    DefineEnv, ForbidRule, InnerMatch, LowerError, MessageTemplate, SourcePlan, TokenDef, TokenExpr, WhereExpr,
};
use crate::{ExprAst, Interner, LiteralAst, PatternDeclAst, RuleAst, SourceAst};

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
    let strings = lower_strings(&ast.strings)?;
    let interpolations = lower_interpolations(&ast.interpolations)?;
    let custom_tokens = lower_token_decls(&ast.token_decls)?;
    let pattern_indices = collect_pattern_indices(&ast.pattern_decls, &custom_tokens)?;
    let ctx = LowerCtx {
        custom_tokens: &custom_tokens,
        pattern_indices: &pattern_indices,
        pattern_decls: &ast.pattern_decls,
    };
    let mut tokens: Vec<TokenDef> = Vec::new();
    let mut patterns = Vec::with_capacity(ast.pattern_decls.len());

    for decl in &ast.pattern_decls {
        patterns.push(lower_pattern_item(&decl.body, &ctx, &mut tokens, None)?);
    }

    let mut facts = Vec::with_capacity(ast.fact_decls.len());
    let mut fact_names = BTreeSet::new();

    for decl in &ast.fact_decls {
        if !fact_names.insert(decl.name.clone()) {
            return Err(LowerError::new(
                format!("duplicate fact '{}'", decl.name),
                decl.name_span,
            ));
        }

        facts.push(lower_fact_decl(decl, &ctx, defines, &mut tokens)?);
    }

    let mut rules: Vec<ForbidRule> = Vec::with_capacity(ast.rules.len());

    for rule in &ast.rules {
        rules.push(lower_forbid_rule(rule, &ctx, defines, &mut tokens, interner)?);
    }

    let mut fact_rules = Vec::with_capacity(ast.fact_rules.len());

    for rule in &ast.fact_rules {
        fact_rules.push(lower_fact_rule(rule, &facts, &ctx, defines, interner)?);
    }

    let mut unique_rules = Vec::with_capacity(ast.unique_rules.len());

    for rule in &ast.unique_rules {
        unique_rules.push(lower_unique_rule(rule, &facts, interner)?);
    }

    validate_custom_token_overlaps(&tokens, &ast.token_decls)?;

    Ok(SourcePlan {
        name,
        file_set: ast.file_set.as_ref().map(|lit| lit.value.clone()),
        includes: ast.includes.clone(),
        excludes: ast.excludes.clone(),
        presets: ast.presets.clone(),
        comments,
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

fn lower_forbid_rule(
    rule: &RuleAst,
    ctx: &LowerCtx<'_>,
    defines: &DefineEnv,
    tokens: &mut Vec<TokenDef>,
    interner: &mut Interner,
) -> Result<ForbidRule, LowerError> {
    let mut captures = validate_guaranteed_captures(&rule.pattern, rule.id_span)?;
    let steps = lower_rule_steps(&rule.pattern, ctx, tokens, None)?;
    let inner_match = match &rule.inner_match {
        Some(inner_items) => {
            captures.extend(validate_guaranteed_captures(inner_items, rule.id_span)?);
            let sub = lower_subpattern(inner_items, ctx)?;
            Some(InnerMatch {
                steps: sub.steps,
                tokens: sub.tokens,
                patterns: sub.patterns,
            })
        }
        None => None,
    };
    let filter = lower_forbid_filter(rule.filter.as_ref(), &captures, ctx, defines)?;
    let report = lower_report(rule, &captures)?;
    let message = MessageTemplate::compile(&rule.message.value, &captures, rule.message.span)?;
    let why = compile_optional_why(rule.why.as_ref(), &captures)?;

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
        tags: rule.tags.clone(),
    })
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
