// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowers top-level `derive` join rules (in topological order) and cross-source `for each` query rules.
use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::lower::{LowerCtx, fact_field_set, lower_expr, reject_span_ordering};
use super::lower_cross::validate_expr_cross_refs;
use super::{
    ComputedField, DefineEnv, DerivedKeyPair, DerivedRule, ErrorOrigin, LocatedLowerError, LowerError, MessageTemplate,
    QueryRule, SourcePlan,
};

use crate::{DeriveRuleAst, DerivedJoinKind, FactRefAst, Interner, QueryRuleAst, WhereExpr};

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

/// Looks up the exposed field set (including implicit metadata) of an extracted or derived `Source.Fact`.
pub(super) fn find_fact_fields(
    plans: &[SourcePlan],
    derived: &[DerivedRule],
    interner: &Interner,
    fact: &FactRefAst,
) -> Result<BTreeSet<String>, LowerError> {
    if let Some(plan) = plans
        .iter()
        .find(|plan| interner.resolve(plan.name) == fact.source_name)
    {
        if let Some(def) = plan.facts.iter().find(|def| def.name == fact.fact_name) {
            return Ok(fact_field_set(def));
        }

        if let Some(found) = find_derived_fields(derived, &fact.source_name, &fact.fact_name) {
            return Ok(found);
        }

        return Err(LowerError::new(
            format!("unknown fact '{}.{}'", fact.source_name, fact.fact_name),
            fact.span,
        ));
    }

    if let Some(found) = find_derived_fields(derived, &fact.source_name, &fact.fact_name) {
        return Ok(found);
    }

    Err(LowerError::new(
        format!("unknown source '{}'", fact.source_name),
        fact.span,
    ))
}

fn find_derived_fields(derived: &[DerivedRule], source_name: &str, fact_name: &str) -> Option<BTreeSet<String>> {
    derived
        .iter()
        .find(|rule| rule.output_source == source_name && rule.output_fact == fact_name)
        .map(|rule| {
            let mut fields: BTreeSet<String> = META_FIELDS.into_iter().map(str::to_string).collect();

            fields.extend(rule.fields.iter().cloned());

            fields
        })
}

/// Returns `true` when `fact` is a source fact declaring its own capture or computed field named `span`.
fn fact_declares_span(plans: &[SourcePlan], interner: &Interner, fact: &FactRefAst) -> bool {
    let Some(plan) = plans
        .iter()
        .find(|plan| interner.resolve(plan.name) == fact.source_name)
    else {
        return false;
    };

    let Some(def) = plan.facts.iter().find(|def| def.name == fact.fact_name) else {
        return false;
    };

    def.fields.iter().any(|name| name == "span")
        || def.computed.iter().any(|field| field.name == "span")
        || def.deferred_computed.iter().any(|field| field.name == "span")
}

/// Lowers `derive_asts` into topologically ordered [`DerivedRule`]s, rejecting duplicates and cycles.
pub fn lower_derived_rules(
    derive_asts: &[DeriveRuleAst],
    plans: &[SourcePlan],
    interner: &Interner,
) -> Result<Vec<DerivedRule>, LowerError> {
    lower_derived_rules_located(derive_asts, plans, interner)
        .map(|(rules, _)| rules)
        .map_err(|err| err.error)
}

/// Lowers `derive_asts` and returns `(rules, order)`, where `order[i]` indexes `derive_asts`.
pub fn lower_derived_rules_located(
    derive_asts: &[DeriveRuleAst],
    plans: &[SourcePlan],
    interner: &Interner,
) -> Result<(Vec<DerivedRule>, Vec<usize>), LocatedLowerError> {
    lower_derived_rules_located_with_defines(derive_asts, plans, &DefineEnv::empty(), interner)
}

/// Lowers `derive_asts`, expanding `define` calls with `defines`, and returns `(rules, order)`.
pub fn lower_derived_rules_located_with_defines(
    derive_asts: &[DeriveRuleAst],
    plans: &[SourcePlan],
    defines: &DefineEnv,
    interner: &Interner,
) -> Result<(Vec<DerivedRule>, Vec<usize>), LocatedLowerError> {
    let mut output_index: BTreeMap<(String, String), usize> = BTreeMap::new();

    for (idx, rule) in derive_asts.iter().enumerate() {
        if let Some(plan) = plans
            .iter()
            .find(|plan| interner.resolve(plan.name) == rule.output.source_name)
            && plan.facts.iter().any(|def| def.name == rule.output.fact_name)
        {
            return Err(LocatedLowerError::new(
                ErrorOrigin::Derive(idx),
                LowerError::new(
                    format!(
                        "derived fact '{}.{}' conflicts with source fact of the same name",
                        rule.output.source_name, rule.output.fact_name
                    ),
                    rule.output.span,
                ),
            ));
        }

        let key = (rule.output.source_name.clone(), rule.output.fact_name.clone());

        if output_index.insert(key, idx).is_some() {
            return Err(LocatedLowerError::new(
                ErrorOrigin::Derive(idx),
                LowerError::new(
                    format!(
                        "duplicate derived fact '{}.{}'",
                        rule.output.source_name, rule.output.fact_name
                    ),
                    rule.output.span,
                ),
            ));
        }
    }

    let order = topo_sort_derives(derive_asts, &output_index)?;
    let mut lowered = Vec::with_capacity(derive_asts.len());

    for &idx in &order {
        let rule = lower_single_derive(&derive_asts[idx], plans, &lowered, defines, interner)
            .map_err(|err| LocatedLowerError::new(ErrorOrigin::Derive(idx), err))?;

        lowered.push(rule);
    }

    Ok((lowered, order))
}

fn topo_sort_derives(
    rules: &[DeriveRuleAst],
    output_index: &BTreeMap<(String, String), usize>,
) -> Result<Vec<usize>, LocatedLowerError> {
    // 0 = unvisited, 1 = visiting, 2 = visited.
    let mut state = vec![0u8; rules.len()];
    let mut order = Vec::with_capacity(rules.len());

    for idx in 0..rules.len() {
        if state[idx] == 0 {
            visit_derive(idx, rules, output_index, &mut state, &mut order)?;
        }
    }

    Ok(order)
}

fn visit_derive(
    idx: usize,
    rules: &[DeriveRuleAst],
    output_index: &BTreeMap<(String, String), usize>,
    state: &mut [u8],
    order: &mut Vec<usize>,
) -> Result<(), LocatedLowerError> {
    state[idx] = 1;
    let rule = &rules[idx];

    let deps: Vec<&FactRefAst> = match rule.kind {
        DerivedJoinKind::Transitive => vec![&rule.left],
        DerivedJoinKind::Union => std::iter::once(&rule.left).chain(rule.unions.iter()).collect(),
        DerivedJoinKind::Inner | DerivedJoinKind::Left => vec![&rule.left, &rule.right],
    };

    for dep in deps {
        visit_derive_dep(idx, dep, rules, output_index, state, order)?;
    }

    state[idx] = 2;
    order.push(idx);

    Ok(())
}

fn visit_derive_dep(
    idx: usize,
    dep: &FactRefAst,
    rules: &[DeriveRuleAst],
    output_index: &BTreeMap<(String, String), usize>,
    state: &mut [u8],
    order: &mut Vec<usize>,
) -> Result<(), LocatedLowerError> {
    let key = (dep.source_name.clone(), dep.fact_name.clone());
    let Some(&dep_idx) = output_index.get(&key) else {
        return Ok(());
    };

    if state[dep_idx] == 1 {
        let rule = &rules[idx];

        return Err(LocatedLowerError::new(
            ErrorOrigin::Derive(idx),
            LowerError::new(
                format!(
                    "cyclic derived fact dependency involving '{}.{}'",
                    rule.output.source_name, rule.output.fact_name
                ),
                dep.span,
            ),
        ));
    }

    if state[dep_idx] == 0 {
        visit_derive(dep_idx, rules, output_index, state, order)?;
    }

    Ok(())
}

fn lower_single_derive(
    rule: &DeriveRuleAst,
    plans: &[SourcePlan],
    lowered: &[DerivedRule],
    defines: &DefineEnv,
    interner: &Interner,
) -> Result<DerivedRule, LowerError> {
    if rule.kind == DerivedJoinKind::Union {
        return lower_union_derive(rule, plans, lowered, defines, interner);
    }

    let left_fields = find_fact_fields(plans, lowered, interner, &rule.left)?;
    let right_fields = find_fact_fields(plans, lowered, interner, &rule.right)?;

    if rule.alias == "file" {
        return Err(LowerError::new(
            "derive alias 'file' conflicts with implicit 'file.*' metadata",
            rule.alias_span,
        ));
    }

    let mut row_fields = init_join_row_fields(rule, &left_fields)?;
    let on = lower_derive_key_pairs(rule, &left_fields, &right_fields)?;

    for field in &right_fields {
        row_fields.insert(format!("{}.{field}", rule.alias));
    }

    let span_meta = BTreeSet::from(["span".to_string(), format!("{}.span", rule.alias)]);
    let body = lower_derive_body(rule, row_fields, &span_meta, defines)?;

    Ok(DerivedRule {
        output_source: rule.output.source_name.clone(),
        output_fact: rule.output.fact_name.clone(),
        left_source: rule.left.source_name.clone(),
        left_fact: rule.left.fact_name.clone(),
        kind: rule.kind,
        right_source: rule.right.source_name.clone(),
        right_fact: rule.right.fact_name.clone(),
        alias: rule.alias.clone(),
        on,
        max_depth: rule.max_depth,
        unions: Vec::new(),
        filter: body.filter,
        computed: body.computed,
        right_fields: right_fields.into_iter().collect(),
        fields: body.fields,
    })
}

fn init_join_row_fields(rule: &DeriveRuleAst, left_fields: &BTreeSet<String>) -> Result<BTreeSet<String>, LowerError> {
    let mut row_fields = left_fields.clone();

    if rule.kind == DerivedJoinKind::Transitive {
        if left_fields.contains("depth") {
            return Err(LowerError::new(
                format!(
                    "transitive derive field 'depth' collides with existing field 'depth' on '{}.{}'",
                    rule.left.source_name, rule.left.fact_name
                ),
                rule.output.span,
            ));
        }

        row_fields.insert("depth".to_string());
    } else {
        let matched_key = format!("{}.matched", rule.alias);

        if left_fields.contains(&matched_key) {
            return Err(LowerError::new(
                format!(
                    "derive alias '{}' collides with existing field '{matched_key}'; choose another alias with 'as'",
                    rule.alias
                ),
                rule.alias_span,
            ));
        }

        row_fields.insert(matched_key);
    }

    Ok(row_fields)
}

fn lower_derive_key_pairs(
    rule: &DeriveRuleAst,
    left_fields: &BTreeSet<String>,
    right_fields: &BTreeSet<String>,
) -> Result<Vec<DerivedKeyPair>, LowerError> {
    let mut on = Vec::with_capacity(rule.on.len());

    for pair in &rule.on {
        if !left_fields.contains(&pair.left.value) {
            return Err(LowerError::new(
                format!(
                    "unknown join key '{}' on '{}.{}'",
                    pair.left.value, rule.left.source_name, rule.left.fact_name
                ),
                pair.left.span,
            ));
        }

        if !right_fields.contains(&pair.right.value) {
            return Err(LowerError::new(
                format!(
                    "unknown join key '{}' on '{}.{}'",
                    pair.right.value, rule.right.source_name, rule.right.fact_name
                ),
                pair.right.span,
            ));
        }

        on.push(DerivedKeyPair {
            left: pair.left.value.clone(),
            right: pair.right.value.clone(),
        });
    }

    Ok(on)
}

fn lower_union_derive(
    rule: &DeriveRuleAst,
    plans: &[SourcePlan],
    lowered: &[DerivedRule],
    defines: &DefineEnv,
    interner: &Interner,
) -> Result<DerivedRule, LowerError> {
    let base_all = find_fact_fields(plans, lowered, interner, &rule.left)?;
    let base_fields = without_meta_fields(&base_all);
    let mut unions = Vec::with_capacity(rule.unions.len());

    for union_ref in &rule.unions {
        let candidate_all = find_fact_fields(plans, lowered, interner, union_ref)?;
        let candidate = without_meta_fields(&candidate_all);

        check_union_fields_match(rule, union_ref, &base_fields, &candidate)?;
        unions.push((union_ref.source_name.clone(), union_ref.fact_name.clone()));
    }

    let span_meta = BTreeSet::from(["span".to_string()]);
    let body = lower_derive_body(rule, base_all, &span_meta, defines)?;

    Ok(DerivedRule {
        output_source: rule.output.source_name.clone(),
        output_fact: rule.output.fact_name.clone(),
        left_source: rule.left.source_name.clone(),
        left_fact: rule.left.fact_name.clone(),
        kind: DerivedJoinKind::Union,
        right_source: rule.left.source_name.clone(),
        right_fact: rule.left.fact_name.clone(),
        alias: String::new(),
        on: Vec::new(),
        max_depth: None,
        unions,
        filter: body.filter,
        computed: body.computed,
        right_fields: Vec::new(),
        fields: body.fields,
    })
}

struct DeriveBody {
    filter: Option<WhereExpr>,
    computed: Vec<ComputedField>,
    fields: Vec<String>,
}

fn without_meta_fields(fields: &BTreeSet<String>) -> BTreeSet<String> {
    let mut filtered = fields.clone();

    for meta in META_FIELDS {
        filtered.remove(meta);
    }

    filtered
}

fn check_union_fields_match(
    rule: &DeriveRuleAst,
    union_ref: &FactRefAst,
    base_fields: &BTreeSet<String>,
    candidate: &BTreeSet<String>,
) -> Result<(), LowerError> {
    let missing: Vec<&str> = base_fields.difference(candidate).map(String::as_str).collect();
    let extra: Vec<&str> = candidate.difference(base_fields).map(String::as_str).collect();

    if missing.is_empty() && extra.is_empty() {
        return Ok(());
    }

    let mut details = Vec::new();

    if !missing.is_empty() {
        details.push(format!("missing [{}]", missing.join(", ")));
    }

    if !extra.is_empty() {
        details.push(format!("extra [{}]", extra.join(", ")));
    }

    Err(LowerError::new(
        format!(
            "union input '{}.{}' does not match fields of '{}.{}': {}",
            union_ref.source_name,
            union_ref.fact_name,
            rule.left.source_name,
            rule.left.fact_name,
            details.join(", ")
        ),
        union_ref.span,
    ))
}

fn lower_derive_body(
    rule: &DeriveRuleAst,
    mut output_fields: BTreeSet<String>,
    span_meta: &BTreeSet<String>,
    defines: &DefineEnv,
) -> Result<DeriveBody, LowerError> {
    let (tokens, patterns) = (HashMap::new(), HashMap::new());
    let ctx = LowerCtx {
        custom_tokens: &tokens,
        pattern_indices: &patterns,
        pattern_decls: &[],
    };

    let filter = lower_derive_filter(rule.filter.as_ref(), &output_fields, span_meta, defines, &ctx)?;
    let mut computed = Vec::with_capacity(rule.computed.len());

    for field in &rule.computed {
        let lowered = lower_derive_computed_field(rule, field, &mut output_fields, span_meta, defines, &ctx)?;

        computed.push(lowered);
    }

    for meta in META_FIELDS {
        output_fields.remove(meta);
    }

    Ok(DeriveBody {
        filter,
        computed,
        fields: output_fields.into_iter().collect(),
    })
}

fn lower_derive_filter(
    filter: Option<&crate::ExprAst>,
    output_fields: &BTreeSet<String>,
    span_meta: &BTreeSet<String>,
    defines: &DefineEnv,
    ctx: &LowerCtx<'_>,
) -> Result<Option<WhereExpr>, LowerError> {
    let Some(expr) = filter else {
        return Ok(None);
    };

    let expr = defines.expand_expr(expr)?;

    reject_scoped_pattern_ops(&expr)?;
    reject_span_ordering(&expr, span_meta)?;

    Ok(Some(lower_expr(&expr, output_fields, ctx)?))
}

fn lower_derive_computed_field(
    rule: &DeriveRuleAst,
    field: &crate::ComputedFieldAst,
    output_fields: &mut BTreeSet<String>,
    span_meta: &BTreeSet<String>,
    defines: &DefineEnv,
    ctx: &LowerCtx<'_>,
) -> Result<ComputedField, LowerError> {
    if output_fields.contains(&field.name) {
        return Err(LowerError::new(
            format!(
                "duplicate field '{}' on derived fact '{}.{}'",
                field.name, rule.output.source_name, rule.output.fact_name
            ),
            field.name_span,
        ));
    }

    let expanded = defines.expand_expr(&field.expr)?;

    reject_scoped_pattern_ops(&expanded)?;
    reject_span_ordering(&expanded, span_meta)?;
    let expr = lower_expr(&expanded, output_fields, ctx)?;

    output_fields.insert(field.name.clone());

    Ok(ComputedField {
        name: field.name.clone(),
        expr,
    })
}

/// Lowers top-level `for each <var> in <Source>.<Fact>` rules against extracted and derived facts.
pub fn lower_query_rules(
    query_asts: &[QueryRuleAst],
    plans: &[SourcePlan],
    derived: &[DerivedRule],
    interner: &mut Interner,
) -> Result<Vec<QueryRule>, LowerError> {
    lower_query_rules_with_defines(query_asts, plans, derived, &DefineEnv::empty(), interner)
}

/// Lowers top-level `for each` rules, expanding `define` calls with `defines`.
pub fn lower_query_rules_with_defines(
    query_asts: &[QueryRuleAst],
    plans: &[SourcePlan],
    derived: &[DerivedRule],
    defines: &DefineEnv,
    interner: &mut Interner,
) -> Result<Vec<QueryRule>, LowerError> {
    let (tokens, patterns) = (HashMap::new(), HashMap::new());
    let ctx = LowerCtx {
        custom_tokens: &tokens,
        pattern_indices: &patterns,
        pattern_decls: &[],
    };

    let env = QueryLowerEnv {
        plans,
        derived,
        defines,
        ctx: &ctx,
    };

    query_asts
        .iter()
        .map(|rule| lower_single_query_rule(rule, &env, interner))
        .collect()
}

struct QueryLowerEnv<'a> {
    plans: &'a [SourcePlan],
    derived: &'a [DerivedRule],
    defines: &'a DefineEnv,
    ctx: &'a LowerCtx<'a>,
}

fn lower_single_query_rule(
    rule: &QueryRuleAst,
    env: &QueryLowerEnv<'_>,
    interner: &mut Interner,
) -> Result<QueryRule, LowerError> {
    let fields = find_fact_fields(env.plans, env.derived, interner, &rule.target)?;
    let allowed: BTreeSet<String> = fields
        .into_iter()
        .map(|field| format!("{}.{field}", rule.var))
        .collect();

    let filter = lower_query_filter(rule, &allowed, env, interner)?;
    let message = MessageTemplate::compile(&rule.message.value, &allowed, rule.message.span)?;
    let why = rule
        .why
        .as_ref()
        .map(|why_lit| MessageTemplate::compile(&why_lit.value, &allowed, why_lit.span))
        .transpose()?;

    Ok(QueryRule {
        id: interner.intern(&rule.id),
        severity: rule.severity,
        var: rule.var.clone(),
        source: rule.target.source_name.clone(),
        fact: rule.target.fact_name.clone(),
        filter,
        message,
        why,
        tags: rule.tags.clone(),
    })
}

fn lower_query_filter(
    rule: &QueryRuleAst,
    allowed: &BTreeSet<String>,
    env: &QueryLowerEnv<'_>,
    interner: &Interner,
) -> Result<Option<WhereExpr>, LowerError> {
    let Some(expr) = &rule.filter else {
        return Ok(None);
    };

    let expr = env.defines.expand_expr(expr)?;

    reject_scoped_pattern_ops(&expr)?;

    if !fact_declares_span(env.plans, interner, &rule.target) {
        let span_meta = BTreeSet::from([format!("{}.span", rule.var)]);

        reject_span_ordering(&expr, &span_meta)?;
    }

    let lowered_expr = lower_expr(&expr, allowed, env.ctx)?;

    validate_expr_cross_refs(&lowered_expr, env.plans, env.derived, interner)?;

    Ok(Some(lowered_expr))
}

pub(super) fn reject_scoped_pattern_ops(expr: &crate::ExprAst) -> Result<(), LowerError> {
    use crate::ExprAst;

    match expr {
        ExprAst::Contains { target_span, .. } => Err(LowerError::new(
            "'contains' cannot be used in a top-level 'derive' or 'for each' rule",
            *target_span,
        )),
        ExprAst::Count { target_span, .. } => Err(LowerError::new(
            "pattern 'count(target, pattern)' cannot be used in a top-level 'derive' or 'for each' rule",
            *target_span,
        )),
        ExprAst::GroupSum { span, .. } => Err(LowerError::new(
            "group 'sum(field)' can only be used in a 'group' rule",
            *span,
        )),
        ExprAst::GroupCount { span, .. } => Err(LowerError::new(
            "group 'count()' can only be used in a 'group' rule",
            *span,
        )),
        ExprAst::Quantify { target_span, .. } | ExprAst::QuantifyPattern { target_span, .. } => Err(LowerError::new(
            "balanced-group quantifiers cannot be used in a top-level 'derive' or 'for each' rule",
            *target_span,
        )),
        ExprAst::Item { target_span, .. } => Err(LowerError::new(
            "'item(...)' cannot be used in a top-level 'derive' or 'for each' rule",
            *target_span,
        )),
        ExprAst::ItemCount { target_span, .. } => Err(LowerError::new(
            "'item_count(...)' cannot be used in a top-level 'derive' or 'for each' rule",
            *target_span,
        )),
        ExprAst::HasComment { target_span, .. } => Err(LowerError::new(
            "'has_comment(...)' cannot be used in a top-level 'derive' or 'for each' rule",
            *target_span,
        )),
        ExprAst::Not(inner) => reject_scoped_pattern_ops(inner),
        ExprAst::Compare { left, right, .. }
        | ExprAst::And(left, right)
        | ExprAst::Or(left, right)
        | ExprAst::Concat(left, right)
        | ExprAst::Sub(left, right) => {
            reject_scoped_pattern_ops(left)?;

            reject_scoped_pattern_ops(right)
        }
        ExprAst::In { value, items, .. } => {
            reject_scoped_pattern_ops(value)?;

            reject_scoped_slice(items)
        }
        ExprAst::Call { receiver, args, .. } => {
            reject_scoped_pattern_ops(receiver)?;

            reject_scoped_slice(args)
        }
        ExprAst::CallDefine { args, .. } => reject_scoped_slice(args),
        ExprAst::Resolve { text, .. } => reject_scoped_pattern_ops(text),
        _ => Ok(()),
    }
}

fn reject_scoped_slice(exprs: &[crate::ExprAst]) -> Result<(), LowerError> {
    for expr in exprs {
        reject_scoped_pattern_ops(expr)?;
    }

    Ok(())
}
