// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowers top-level `group ... by (...)` rules against compiled source plans.
use std::collections::{BTreeSet, HashMap};

use super::lower::{LowerCtx, check_join_key, lower_expr, reject_span_ordering};
use super::lower_derive::find_fact_fields;
use super::{
    DefineEnv, DerivedRule, GroupCountRef, GroupRule, GroupSumRef, LowerError, MessageTemplate, SourcePlan, WhereExpr,
};
use crate::{ExprAst, FactRefAst, GroupRuleAst, Interner, LiteralAst};

const META_FIELDS: [&str; 9] = [
    "file.path",
    "file.dir",
    "file.name",
    "file.ext",
    "line",
    "end_line",
    "start",
    "end",
    "span",
];

/// Lowers top-level `group ... by (...)` aggregation rules against all compiled source plans.
pub fn lower_group_rules(
    group_asts: &[GroupRuleAst],
    plans: &[SourcePlan],
    interner: &mut Interner,
) -> Result<Vec<GroupRule>, LowerError> {
    lower_group_rules_with_derived(group_asts, plans, &[], interner)
}

/// Lowers top-level `group ... by (...)` rules against both extracted source facts and derived facts.
pub fn lower_group_rules_with_derived(
    group_asts: &[GroupRuleAst],
    plans: &[SourcePlan],
    derived: &[DerivedRule],
    interner: &mut Interner,
) -> Result<Vec<GroupRule>, LowerError> {
    lower_group_rules_with_defines(group_asts, plans, derived, &DefineEnv::empty(), interner)
}

/// Lowers top-level `group ... by (...)` rules, expanding `define` calls with `defines`.
pub fn lower_group_rules_with_defines(
    group_asts: &[GroupRuleAst],
    plans: &[SourcePlan],
    derived: &[DerivedRule],
    defines: &DefineEnv,
    interner: &mut Interner,
) -> Result<Vec<GroupRule>, LowerError> {
    let mut lowered = Vec::with_capacity(group_asts.len());
    let env = GroupLowerEnv {
        plans,
        derived,
        defines,
    };

    for rule in group_asts {
        lowered.push(lower_single_group_rule(rule, &env, interner)?);
    }

    Ok(lowered)
}

struct GroupLowerEnv<'a> {
    plans: &'a [SourcePlan],
    derived: &'a [DerivedRule],
    defines: &'a DefineEnv,
}

fn lower_single_group_rule(
    rule: &GroupRuleAst,
    env: &GroupLowerEnv<'_>,
    interner: &mut Interner,
) -> Result<GroupRule, LowerError> {
    let target_fields = find_fact_fields(env.plans, env.derived, interner, &rule.target)?;
    let (by, mut allowed) = build_group_keys(rule, &target_fields)?;
    let expanded_filter = env.defines.expand_expr(&rule.filter)?;
    if by.iter().any(|key| key == "span") {
        let span_meta = BTreeSet::from(["span".to_string()]);
        reject_span_ordering(&expanded_filter, &span_meta)?;
    }

    let mut counts = Vec::new();
    let mut sums = Vec::new();
    let ctx = GroupLowerCtx {
        plans: env.plans,
        derived: env.derived,
        interner,
        by: &rule.by,
        target: &rule.target,
        target_fields: &target_fields,
        allowed: &allowed,
    };
    let filter = lower_group_expr(&expanded_filter, &ctx, &mut counts, &mut sums)?;
    extend_group_template_fields(&mut allowed, &by, &counts, &sums);
    let message = MessageTemplate::compile(&rule.message.value, &allowed, rule.message.span)?;
    let why = rule
        .why
        .as_ref()
        .map(|why_lit| MessageTemplate::compile(&why_lit.value, &allowed, why_lit.span))
        .transpose()?;

    Ok(GroupRule {
        id: interner.intern(&rule.id),
        severity: rule.severity,
        target_source: rule.target.source_name.clone(),
        target_fact: rule.target.fact_name.clone(),
        by,
        counts,
        sums,
        filter,
        message,
        why,
        tags: rule.tags.clone(),
    })
}

fn build_group_keys(
    rule: &GroupRuleAst,
    target_fields: &BTreeSet<String>,
) -> Result<(Vec<String>, BTreeSet<String>), LowerError> {
    let mut by = Vec::with_capacity(rule.by.len());
    let mut allowed: BTreeSet<String> = META_FIELDS.into_iter().map(str::to_string).collect();

    for key in &rule.by {
        check_join_key(key, &rule.target, target_fields)?;
        allowed.insert(key.value.clone());
        by.push(key.value.clone());
    }

    Ok((by, allowed))
}

fn extend_group_template_fields(
    allowed: &mut BTreeSet<String>,
    by: &[String],
    counts: &[GroupCountRef],
    sums: &[GroupSumRef],
) {
    allowed.insert("count()".to_string());
    if !by.iter().any(|key| key == "count") {
        allowed.insert("count".to_string());
    }
    for count_ref in counts {
        allowed.insert(count_ref.key.clone());
    }
    for sum_ref in sums {
        allowed.insert(sum_ref.key.clone());
    }
}

struct GroupLowerCtx<'a> {
    plans: &'a [SourcePlan],
    derived: &'a [DerivedRule],
    interner: &'a Interner,
    by: &'a [LiteralAst],
    target: &'a FactRefAst,
    target_fields: &'a BTreeSet<String>,
    allowed: &'a BTreeSet<String>,
}

fn lower_group_expr(
    ast: &ExprAst,
    ctx: &GroupLowerCtx<'_>,
    counts: &mut Vec<GroupCountRef>,
    sums: &mut Vec<GroupSumRef>,
) -> Result<WhereExpr, LowerError> {
    match ast {
        ExprAst::GroupCount { fact: None, .. } => Ok(WhereExpr::Capture("count()".to_string())),
        ExprAst::GroupCount { fact: Some(fact), .. } => lower_group_count(fact, ctx, counts),
        ExprAst::GroupSum { field, .. } => lower_group_sum(field, ctx, sums),
        ExprAst::Count { target_span, .. } => Err(LowerError::new(
            "pattern 'count(target, pattern)' cannot be used in a 'group' rule",
            *target_span,
        )),
        ExprAst::Contains { target_span, .. } => Err(LowerError::new(
            "'contains' cannot be used in a 'group' rule",
            *target_span,
        )),
        ExprAst::Quantify { target_span, .. } => Err(LowerError::new(
            "balanced-group quantifiers cannot be used in a 'group' rule",
            *target_span,
        )),
        ExprAst::Item { target_span, .. } => Err(LowerError::new(
            "'item(...)' cannot be used in a 'group' rule",
            *target_span,
        )),
        ExprAst::ItemCount { target_span, .. } => Err(LowerError::new(
            "'item_count(...)' cannot be used in a 'group' rule",
            *target_span,
        )),
        ExprAst::ExistsFact { query }
        | ExprAst::CountFact { query }
        | ExprAst::SumFact { query, .. }
        | ExprAst::LookupFact { query, .. } => Err(LowerError::new(
            "cross-fact expressions cannot be used in a 'group' rule",
            query.target.span,
        )),
        ExprAst::Resolve { target, .. } => Err(LowerError::new(
            "cross-fact expressions cannot be used in a 'group' rule",
            target.span,
        )),
        ExprAst::Concat(left, right) => lower_group_pair(left, right, ctx, counts, sums, WhereExpr::Concat),
        ExprAst::Sub(left, right) => lower_group_pair(left, right, ctx, counts, sums, WhereExpr::Sub),
        ExprAst::And(left, right) => lower_group_pair(left, right, ctx, counts, sums, WhereExpr::And),
        ExprAst::Or(left, right) => lower_group_pair(left, right, ctx, counts, sums, WhereExpr::Or),
        ExprAst::Not(inner) => Ok(WhereExpr::Not(Box::new(lower_group_expr(inner, ctx, counts, sums)?))),
        ExprAst::Compare { op, left, right } => Ok(WhereExpr::Compare {
            op: *op,
            left: Box::new(lower_group_expr(left, ctx, counts, sums)?),
            right: Box::new(lower_group_expr(right, ctx, counts, sums)?),
        }),
        ExprAst::In { value, items, negated } => lower_group_in(value, items, *negated, ctx, counts, sums),
        ExprAst::Call {
            receiver, method, args, ..
        } => lower_group_call(receiver, *method, args, ctx, counts, sums),
        other => lower_group_fallback(other, ctx.allowed),
    }
}

fn lower_group_count(
    fact: &FactRefAst,
    ctx: &GroupLowerCtx<'_>,
    counts: &mut Vec<GroupCountRef>,
) -> Result<WhereExpr, LowerError> {
    let fields = find_fact_fields(ctx.plans, ctx.derived, ctx.interner, fact)?;
    for key in ctx.by {
        check_join_key(key, fact, &fields)?;
    }
    let key = format!("count({}.{})", fact.source_name, fact.fact_name);
    if !counts.iter().any(|entry| entry.key == key) {
        counts.push(GroupCountRef {
            source: fact.source_name.clone(),
            fact: fact.fact_name.clone(),
            key: key.clone(),
        });
    }
    Ok(WhereExpr::Capture(key))
}

fn lower_group_sum(
    field: &LiteralAst,
    ctx: &GroupLowerCtx<'_>,
    sums: &mut Vec<GroupSumRef>,
) -> Result<WhereExpr, LowerError> {
    if !ctx.target_fields.contains(&field.value) {
        return Err(LowerError::new(
            format!(
                "unknown field '{}' on '{}.{}'",
                field.value, ctx.target.source_name, ctx.target.fact_name
            ),
            field.span,
        ));
    }
    let key = format!("sum({})", field.value);
    if !sums.iter().any(|entry| entry.key == key) {
        sums.push(GroupSumRef {
            field: field.value.clone(),
            key: key.clone(),
        });
    }
    Ok(WhereExpr::Capture(key))
}

fn lower_group_pair(
    left: &ExprAst,
    right: &ExprAst,
    ctx: &GroupLowerCtx<'_>,
    counts: &mut Vec<GroupCountRef>,
    sums: &mut Vec<GroupSumRef>,
    build: fn(Box<WhereExpr>, Box<WhereExpr>) -> WhereExpr,
) -> Result<WhereExpr, LowerError> {
    Ok(build(
        Box::new(lower_group_expr(left, ctx, counts, sums)?),
        Box::new(lower_group_expr(right, ctx, counts, sums)?),
    ))
}

fn lower_group_in(
    value: &ExprAst,
    items: &[ExprAst],
    negated: bool,
    ctx: &GroupLowerCtx<'_>,
    counts: &mut Vec<GroupCountRef>,
    sums: &mut Vec<GroupSumRef>,
) -> Result<WhereExpr, LowerError> {
    let lowered_items = items
        .iter()
        .map(|item| lower_group_expr(item, ctx, counts, sums))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(WhereExpr::In {
        value: Box::new(lower_group_expr(value, ctx, counts, sums)?),
        items: lowered_items,
        negated,
    })
}

fn lower_group_call(
    receiver: &ExprAst,
    method: crate::StringMethod,
    args: &[ExprAst],
    ctx: &GroupLowerCtx<'_>,
    counts: &mut Vec<GroupCountRef>,
    sums: &mut Vec<GroupSumRef>,
) -> Result<WhereExpr, LowerError> {
    let lowered_args = args
        .iter()
        .map(|arg| lower_group_expr(arg, ctx, counts, sums))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(WhereExpr::Call {
        receiver: Box::new(lower_group_expr(receiver, ctx, counts, sums)?),
        method,
        args: lowered_args,
    })
}

fn lower_group_fallback(ast: &ExprAst, allowed: &BTreeSet<String>) -> Result<WhereExpr, LowerError> {
    let (tokens, patterns) = (HashMap::new(), HashMap::new());
    let expr_ctx = LowerCtx {
        custom_tokens: &tokens,
        pattern_indices: &patterns,
        pattern_decls: &[],
    };
    lower_expr(ast, allowed, &expr_ctx)
}
