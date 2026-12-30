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

    let ctx = GroupLowerCtx {
        plans: env.plans,
        derived: env.derived,
        interner,
        by: &rule.by,
        target: &rule.target,
        target_fields: &target_fields,
        allowed: &allowed,
    };

    let mut lowerer = GroupExprLowerer {
        ctx: &ctx,
        counts: Vec::new(),
        sums: Vec::new(),
    };

    let filter = lowerer.lower(&expanded_filter)?;
    let counts = lowerer.counts;
    let sums = lowerer.sums;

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

struct GroupExprLowerer<'a> {
    ctx: &'a GroupLowerCtx<'a>,
    counts: Vec<GroupCountRef>,
    sums: Vec<GroupSumRef>,
}

impl GroupExprLowerer<'_> {
    fn lower(&mut self, ast: &ExprAst) -> Result<WhereExpr, LowerError> {
        match ast {
            ExprAst::GroupCount { fact: None, .. } => Ok(WhereExpr::Capture("count()".to_string())),
            ExprAst::GroupCount { fact: Some(fact), .. } => self.lower_count(fact),
            ExprAst::GroupSum { field, .. } => self.lower_sum(field),
            ExprAst::Count { target_span, .. } => Err(LowerError::new(
                "pattern 'count(target, pattern)' cannot be used in a 'group' rule",
                *target_span,
            )),
            ExprAst::Contains { target_span, .. } => Err(LowerError::new(
                "'contains' cannot be used in a 'group' rule",
                *target_span,
            )),
            ExprAst::Quantify { target_span, .. } | ExprAst::QuantifyPattern { target_span, .. } => {
                Err(LowerError::new(
                    "balanced-group quantifiers cannot be used in a 'group' rule",
                    *target_span,
                ))
            }
            ExprAst::Item { target_span, .. } => Err(LowerError::new(
                "'item(...)' cannot be used in a 'group' rule",
                *target_span,
            )),
            ExprAst::ItemCount { target_span, .. } => Err(LowerError::new(
                "'item_count(...)' cannot be used in a 'group' rule",
                *target_span,
            )),
            ExprAst::HasComment { target_span, .. } => Err(LowerError::new(
                "'has_comment(...)' cannot be used in a 'group' rule",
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
            ExprAst::Concat(left, right) => self.lower_pair(left, right, WhereExpr::Concat),
            ExprAst::Sub(left, right) => self.lower_pair(left, right, WhereExpr::Sub),
            ExprAst::And(left, right) => self.lower_pair(left, right, WhereExpr::And),
            ExprAst::Or(left, right) => self.lower_pair(left, right, WhereExpr::Or),
            ExprAst::Not(inner) => Ok(WhereExpr::Not(Box::new(self.lower(inner)?))),
            ExprAst::Compare { op, left, right } => Ok(WhereExpr::Compare {
                op: *op,
                left: Box::new(self.lower(left)?),
                right: Box::new(self.lower(right)?),
            }),
            ExprAst::In { value, items, negated } => self.lower_in(value, items, *negated),
            ExprAst::Call {
                receiver, method, args, ..
            } => self.lower_call(receiver, *method, args),
            other => lower_group_fallback(other, self.ctx.allowed),
        }
    }

    fn lower_count(&mut self, fact: &FactRefAst) -> Result<WhereExpr, LowerError> {
        let fields = find_fact_fields(self.ctx.plans, self.ctx.derived, self.ctx.interner, fact)?;

        for key in self.ctx.by {
            check_join_key(key, fact, &fields)?;
        }

        let key = format!("count({}.{})", fact.source_name, fact.fact_name);

        if !self.counts.iter().any(|entry| entry.key == key) {
            self.counts.push(GroupCountRef {
                source: fact.source_name.clone(),
                fact: fact.fact_name.clone(),
                key: key.clone(),
            });
        }

        Ok(WhereExpr::Capture(key))
    }

    fn lower_sum(&mut self, field: &LiteralAst) -> Result<WhereExpr, LowerError> {
        if !self.ctx.target_fields.contains(&field.value) {
            return Err(LowerError::new(
                format!(
                    "unknown field '{}' on '{}.{}'",
                    field.value, self.ctx.target.source_name, self.ctx.target.fact_name
                ),
                field.span,
            ));
        }

        let key = format!("sum({})", field.value);

        if !self.sums.iter().any(|entry| entry.key == key) {
            self.sums.push(GroupSumRef {
                field: field.value.clone(),
                key: key.clone(),
            });
        }

        Ok(WhereExpr::Capture(key))
    }

    fn lower_pair(
        &mut self,
        left: &ExprAst,
        right: &ExprAst,
        build: fn(Box<WhereExpr>, Box<WhereExpr>) -> WhereExpr,
    ) -> Result<WhereExpr, LowerError> {
        Ok(build(Box::new(self.lower(left)?), Box::new(self.lower(right)?)))
    }

    fn lower_in(&mut self, value: &ExprAst, items: &[ExprAst], negated: bool) -> Result<WhereExpr, LowerError> {
        let lowered_items = items
            .iter()
            .map(|item| self.lower(item))
            .collect::<Result<Vec<_>, _>>()?;

        Ok(WhereExpr::In {
            value: Box::new(self.lower(value)?),
            items: lowered_items,
            negated,
        })
    }

    fn lower_call(
        &mut self,
        receiver: &ExprAst,
        method: crate::StringMethod,
        args: &[ExprAst],
    ) -> Result<WhereExpr, LowerError> {
        let lowered_args = args.iter().map(|arg| self.lower(arg)).collect::<Result<Vec<_>, _>>()?;

        Ok(WhereExpr::Call {
            receiver: Box::new(self.lower(receiver)?),
            method,
            args: lowered_args,
        })
    }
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
