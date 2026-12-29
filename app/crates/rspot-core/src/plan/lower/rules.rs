// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowering for facts, `for each` fact rules, `unique` rules, and top-level joins.
use std::collections::{BTreeSet, HashMap};

use super::super::lower_derive::{find_fact_fields, reject_scoped_pattern_ops};
use super::super::{
    ComputedField, DefineEnv, DerivedRule, FactDef, FactRule, InnerMatch, JoinExemption, JoinRule, LowerError,
    MessageTemplate, RuleStep, SourcePlan, TokenDef, UniqueRule, WhereExpr,
};

use super::expr::{expr_has_cross_fact, expr_reads_any, lower_expr, reject_cross_fact_ops, reject_span_ordering};
use super::pattern::{lower_rule_steps, lower_subpattern, validate_guaranteed_captures};
use super::{LowerCtx, compile_optional_why};
use crate::{
    ComputedFieldAst, FactDeclAst, FactRefAst, FactRuleAst, Interner, JoinExemptionAst, JoinKind, JoinRelation,
    JoinRuleAst, LiteralAst, UniqueRuleAst,
};

/// Lowers top-level cross-file and cross-source join rules against all compiled source plans.
/// Lowers top-level cross-file and cross-source join rules against all compiled source plans.
pub fn lower_join_rules(
    join_asts: &[JoinRuleAst],
    plans: &[SourcePlan],
    interner: &mut Interner,
) -> Result<Vec<JoinRule>, LowerError> {
    lower_join_rules_with_derived(join_asts, plans, &[], interner)
}

/// Lowers top-level join rules against both extracted source facts and derived facts.
pub fn lower_join_rules_with_derived(
    join_asts: &[JoinRuleAst],
    plans: &[SourcePlan],
    derived: &[DerivedRule],
    interner: &mut Interner,
) -> Result<Vec<JoinRule>, LowerError> {
    lower_join_rules_with_defines(join_asts, plans, derived, &DefineEnv::empty(), interner)
}

/// Lowers top-level join rules, expanding `define` calls inside `unless` conditions.
pub fn lower_join_rules_with_defines(
    join_asts: &[JoinRuleAst],
    plans: &[SourcePlan],
    derived: &[DerivedRule],
    defines: &DefineEnv,
    interner: &mut Interner,
) -> Result<Vec<JoinRule>, LowerError> {
    let mut lowered = Vec::with_capacity(join_asts.len());
    let env = JoinLowerEnv {
        plans,
        derived,
        defines,
    };

    for rule in join_asts {
        lowered.push(lower_single_join_rule(rule, &env, interner)?);
    }

    Ok(lowered)
}

struct JoinLowerEnv<'a> {
    plans: &'a [SourcePlan],
    derived: &'a [DerivedRule],
    defines: &'a DefineEnv,
}

fn lower_single_join_rule(
    rule: &JoinRuleAst,
    env: &JoinLowerEnv<'_>,
    interner: &mut Interner,
) -> Result<JoinRule, LowerError> {
    let left_fields = find_fact_fields(env.plans, env.derived, interner, &rule.left)?;
    let right_fields = find_fact_fields(env.plans, env.derived, interner, &rule.right)?;
    let has_parent = rule.kind == JoinKind::Forbid && rule.relation == JoinRelation::Within;
    let allowed = build_join_allowed_fields(&left_fields, has_parent.then_some(&right_fields));
    let on = validate_join_keys(rule, &left_fields, &right_fields)?;
    let exemptions = lower_join_exemptions(
        rule,
        env.plans,
        env.derived,
        env.defines,
        interner,
        has_parent.then_some(&right_fields),
    )?;
    let message = MessageTemplate::compile(&rule.message.value, &allowed, rule.message.span)?;
    let why = compile_optional_why(rule.why.as_ref(), &allowed)?;

    Ok(JoinRule {
        id: interner.intern(&rule.id),
        severity: rule.severity,
        kind: rule.kind,
        left_source: rule.left.source_name.clone(),
        left_fact: rule.left.fact_name.clone(),
        right_source: rule.right.source_name.clone(),
        right_fact: rule.right.fact_name.clone(),
        on,
        relation: rule.relation,
        exemptions,
        message,
        why,
        tags: rule.tags.clone(),
    })
}

fn build_join_allowed_fields(
    left_fields: &BTreeSet<String>,
    parent_fields: Option<&BTreeSet<String>>,
) -> BTreeSet<String> {
    let mut allowed: BTreeSet<String> = CROSS_META_KEYS.into_iter().map(str::to_string).collect();

    allowed.extend(left_fields.iter().cloned());

    if let Some(right_fields) = parent_fields {
        allowed.extend(right_fields.iter().map(|field| format!("parent.{field}")));
    }

    allowed
}

fn validate_join_keys(
    rule: &JoinRuleAst,
    left_fields: &BTreeSet<String>,
    right_fields: &BTreeSet<String>,
) -> Result<Vec<String>, LowerError> {
    let mut on = Vec::with_capacity(rule.on.len());

    for key in &rule.on {
        check_join_key(key, &rule.left, left_fields)?;
        check_join_key(key, &rule.right, right_fields)?;
        on.push(key.value.clone());
    }

    Ok(on)
}

pub(crate) fn check_join_key(key: &LiteralAst, fact: &FactRefAst, fields: &BTreeSet<String>) -> Result<(), LowerError> {
    if fields.contains(&key.value) {
        return Ok(());
    }

    Err(LowerError::new(
        format!(
            "unknown join key '{}' on '{}.{}'",
            key.value, fact.source_name, fact.fact_name
        ),
        key.span,
    ))
}

/// Lowers the `unless` clauses of `rule`; conditions may use left fields (plus `parent.*` for `forbid ... within`).
fn lower_join_exemptions(
    rule: &JoinRuleAst,
    plans: &[SourcePlan],
    derived: &[DerivedRule],
    defines: &DefineEnv,
    interner: &mut Interner,
    parent_fields: Option<&BTreeSet<String>>,
) -> Result<Vec<JoinExemption>, LowerError> {
    let left_fields = find_fact_fields(plans, derived, interner, &rule.left)?;
    let mut condition_fields = left_fields.clone();
    let mut span_meta = BTreeSet::from(["span".to_string()]);

    if let Some(fields) = parent_fields {
        condition_fields.extend(fields.iter().map(|field| format!("parent.{field}")));
        span_meta.insert("parent.span".to_string());
    }

    let env = ExemptionEnv {
        rule,
        plans,
        derived,
        defines,
        interner,
        left_fields: &left_fields,
        condition_fields: &condition_fields,
        span_meta: &span_meta,
    };

    rule.exemptions
        .iter()
        .map(|exemption| lower_single_exemption(exemption, &env))
        .collect()
}

struct ExemptionEnv<'a> {
    rule: &'a JoinRuleAst,
    plans: &'a [SourcePlan],
    derived: &'a [DerivedRule],
    defines: &'a DefineEnv,
    interner: &'a Interner,
    left_fields: &'a BTreeSet<String>,
    condition_fields: &'a BTreeSet<String>,
    span_meta: &'a BTreeSet<String>,
}

fn lower_single_exemption(exemption: &JoinExemptionAst, env: &ExemptionEnv<'_>) -> Result<JoinExemption, LowerError> {
    match exemption {
        JoinExemptionAst::Condition(expr) => {
            let (tokens, patterns) = (HashMap::new(), HashMap::new());
            let ctx = LowerCtx {
                custom_tokens: &tokens,
                pattern_indices: &patterns,
                pattern_decls: &[],
            };

            let expr = env.defines.expand_expr(expr)?;

            reject_cross_fact_ops(&expr, "a join 'unless' condition")?;
            reject_span_ordering(&expr, env.span_meta)?;

            Ok(JoinExemption::Condition(lower_expr(&expr, env.condition_fields, &ctx)?))
        }
        JoinExemptionAst::Related { relation, fact, on } => {
            let fields = find_fact_fields(env.plans, env.derived, env.interner, fact)?;

            for key in on {
                check_join_key(key, &env.rule.left, env.left_fields)?;
                check_join_key(key, fact, &fields)?;
            }

            Ok(JoinExemption::Related {
                relation: *relation,
                source: fact.source_name.clone(),
                fact: fact.fact_name.clone(),
                on: on.iter().map(|key| key.value.clone()).collect(),
            })
        }
    }
}

pub(crate) fn fact_field_set(def: &FactDef) -> BTreeSet<String> {
    let mut fields: BTreeSet<String> = [
        "file.path",
        "file.dir",
        "file.name",
        "file.ext",
        "line",
        "end_line",
        "start",
        "end",
        "span",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();

    fields.extend(def.fields.iter().cloned());
    fields.extend(def.computed.iter().map(|field| field.name.clone()));
    fields.extend(def.deferred_computed.iter().map(|field| field.name.clone()));

    fields
}

pub(super) fn lower_unique_rule(
    rule: &UniqueRuleAst,
    facts: &[FactDef],
    interner: &mut Interner,
) -> Result<UniqueRule, LowerError> {
    let Some(def) = facts.iter().find(|def| def.name == rule.fact_name) else {
        return Err(LowerError::new(
            format!("unknown fact '{}'", rule.fact_name),
            rule.fact_span,
        ));
    };

    let known_fields = collect_fact_rule_fields(def);
    let mut keys = Vec::with_capacity(rule.keys.len());

    for key in &rule.keys {
        if !known_fields.contains(&key.value) {
            return Err(LowerError::new(
                format!("unknown field '{}' on fact '{}'", key.value, def.name),
                key.span,
            ));
        }

        keys.push(key.value.clone());
    }

    let allowed: BTreeSet<String> = keys.iter().cloned().collect();
    let message = MessageTemplate::compile(&rule.message.value, &allowed, rule.message.span)?;
    let why = compile_optional_why(rule.why.as_ref(), &allowed)?;

    Ok(UniqueRule {
        id: interner.intern(&rule.id),
        severity: rule.severity,
        fact_name: rule.fact_name.clone(),
        keys,
        excludes: rule.excludes.clone(),
        message,
        why,
        tags: rule.tags.clone(),
    })
}

fn collect_fact_rule_fields(def: &FactDef) -> BTreeSet<String> {
    let mut fields: BTreeSet<String> = [
        "file.path",
        "file.dir",
        "file.name",
        "file.ext",
        "line",
        "start",
        "end",
        "span",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();

    fields.extend(def.fields.iter().cloned());
    fields.extend(def.computed.iter().map(|field| field.name.clone()));
    fields.extend(def.deferred_computed.iter().map(|field| field.name.clone()));

    fields
}

pub(super) fn lower_fact_rule(
    rule: &FactRuleAst,
    facts: &[FactDef],
    ctx: &LowerCtx<'_>,
    defines: &DefineEnv,
    interner: &mut Interner,
) -> Result<FactRule, LowerError> {
    let Some(def) = facts.iter().find(|def| def.name == rule.fact_name) else {
        return Err(LowerError::new(
            format!("unknown fact '{}'", rule.fact_name),
            rule.fact_span,
        ));
    };

    let mut allowed: BTreeSet<String> = collect_fact_rule_fields(def)
        .into_iter()
        .map(|name| format!("{}.{name}", rule.var))
        .collect();

    let (filter, filter_has_cross) = lower_fact_rule_filter(rule, def, &mut allowed, ctx, defines)?;
    let message = MessageTemplate::compile(&rule.message.value, &allowed, rule.message.span)?;
    let why = compile_optional_why(rule.why.as_ref(), &allowed)?;

    Ok(FactRule {
        id: interner.intern(&rule.id),
        severity: rule.severity,
        var: rule.var.clone(),
        fact_name: rule.fact_name.clone(),
        filter,
        excludes: rule.excludes.clone(),
        message,
        why,
        deferred: def.has_cross_computed() || filter_has_cross,
        tags: rule.tags.clone(),
    })
}

fn lower_fact_rule_filter(
    rule: &FactRuleAst,
    def: &FactDef,
    allowed: &mut BTreeSet<String>,
    ctx: &LowerCtx<'_>,
    defines: &DefineEnv,
) -> Result<(Option<WhereExpr>, bool), LowerError> {
    let Some(raw_filter) = &rule.filter else {
        return Ok((None, false));
    };

    let expanded = defines.expand_expr(raw_filter)?;
    let has_cross = expr_has_cross_fact(&expanded);

    if has_cross {
        allowed.insert(format!("{}.end_line", rule.var));
        reject_scoped_pattern_ops(&expanded)?;
    }

    if !fact_defines_span(def) {
        let span_meta = BTreeSet::from([format!("{}.span", rule.var)]);

        reject_span_ordering(&expanded, &span_meta)?;
    }

    Ok((Some(lower_expr(&expanded, allowed, ctx)?), has_cross))
}

fn fact_defines_span(def: &FactDef) -> bool {
    def.fields.iter().any(|name| name == "span")
        || def.computed.iter().any(|field| field.name == "span")
        || def.deferred_computed.iter().any(|field| field.name == "span")
}

/// Implicit file metadata usable inside computed fact fields.
pub(crate) const FILE_METADATA_KEYS: [&str; 4] = ["file.path", "file.dir", "file.name", "file.ext"];

/// All implicit metadata keys exposed after extraction during cross-fact evaluation.
const CROSS_META_KEYS: [&str; 9] = [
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

pub(super) fn lower_fact_decl(
    decl: &FactDeclAst,
    ctx: &LowerCtx<'_>,
    defines: &DefineEnv,
    tokens: &mut Vec<TokenDef>,
) -> Result<FactDef, LowerError> {
    let shape = lower_fact_shape(decl, ctx, tokens)?;
    let mut known_fields = shape.known_fields;
    let fields = known_fields.iter().cloned().collect();
    let mut computed = Vec::with_capacity(decl.computed.len());
    let mut deferred_computed = Vec::new();
    let mut deferred_names = BTreeSet::new();

    for field in &decl.computed {
        let (lowered_field, is_deferred) =
            lower_computed_field(&decl.name, field, &known_fields, &deferred_names, ctx, defines)?;

        known_fields.insert(lowered_field.name.clone());

        if is_deferred {
            deferred_names.insert(lowered_field.name.clone());
            deferred_computed.push(lowered_field);
        } else {
            computed.push(lowered_field);
        }
    }

    Ok(FactDef {
        name: decl.name.clone(),
        per_file: decl.per_file,
        steps: shape.steps,
        inner_match: shape.inner_match,
        fields,
        computed,
        deferred_computed,
    })
}

struct FactShape {
    known_fields: BTreeSet<String>,
    steps: Vec<RuleStep>,
    inner_match: Option<InnerMatch>,
}

fn lower_fact_shape(
    decl: &FactDeclAst,
    ctx: &LowerCtx<'_>,
    tokens: &mut Vec<TokenDef>,
) -> Result<FactShape, LowerError> {
    if decl.per_file {
        return Ok(FactShape {
            known_fields: BTreeSet::new(),
            steps: Vec::new(),
            inner_match: None,
        });
    }

    let mut known_fields = validate_guaranteed_captures(&decl.pattern, decl.name_span)?;
    let steps = lower_rule_steps(&decl.pattern, ctx, tokens, None)?;
    let inner_match = lower_fact_inner_match(decl, ctx, &mut known_fields)?;

    Ok(FactShape {
        known_fields,
        steps,
        inner_match,
    })
}

fn lower_fact_inner_match(
    decl: &FactDeclAst,
    ctx: &LowerCtx<'_>,
    known_fields: &mut BTreeSet<String>,
) -> Result<Option<InnerMatch>, LowerError> {
    let Some(items) = &decl.inner_match else {
        return Ok(None);
    };

    known_fields.extend(validate_guaranteed_captures(items, decl.name_span)?);
    let sub = lower_subpattern(items, ctx)?;

    Ok(Some(InnerMatch {
        steps: sub.steps,
        tokens: sub.tokens,
        patterns: sub.patterns,
    }))
}

fn lower_computed_field(
    fact_name: &str,
    field: &ComputedFieldAst,
    known_fields: &BTreeSet<String>,
    deferred_names: &BTreeSet<String>,
    ctx: &LowerCtx<'_>,
    defines: &DefineEnv,
) -> Result<(ComputedField, bool), LowerError> {
    if known_fields.contains(&field.name) {
        return Err(LowerError::new(
            format!("duplicate field '{}' on fact '{fact_name}'", field.name),
            field.name_span,
        ));
    }

    let expanded = defines.expand_expr(&field.expr)?;
    let is_deferred = expr_has_cross_fact(&expanded) || expr_reads_any(&expanded, deferred_names);
    let mut scope = known_fields.clone();

    if is_deferred {
        reject_scoped_pattern_ops(&expanded)?;
        let span_meta = BTreeSet::from(["span".to_string()]);

        reject_span_ordering(&expanded, &span_meta)?;
        scope.extend(CROSS_META_KEYS.iter().map(|key| (*key).to_string()));
    } else {
        scope.extend(FILE_METADATA_KEYS.iter().map(|key| (*key).to_string()));
    }

    let expr = lower_expr(&expanded, &scope, ctx)?;

    Ok((
        ComputedField {
            name: field.name.clone(),
            expr,
        },
        is_deferred,
    ))
}
