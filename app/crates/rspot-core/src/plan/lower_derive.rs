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
use crate::{DeriveRuleAst, DerivedJoinKind, FactRefAst, Interner, QueryRuleAst};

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
        let key = (dep.source_name.clone(), dep.fact_name.clone());
        if let Some(&dep_idx) = output_index.get(&key) {
            if state[dep_idx] == 1 {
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
        }
    }

    state[idx] = 2;
    order.push(idx);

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

    for field in &right_fields {
        row_fields.insert(format!("{}.{field}", rule.alias));
    }

    let (tokens, patterns) = (HashMap::new(), HashMap::new());
    let ctx = LowerCtx {
        custom_tokens: &tokens,
        pattern_indices: &patterns,
        pattern_decls: &[],
    };

    let span_meta = BTreeSet::from(["span".to_string(), format!("{}.span", rule.alias)]);
    let filter = match &rule.filter {
        Some(expr) => {
            let expr = defines.expand_expr(expr)?;
            reject_scoped_pattern_ops(&expr)?;
            reject_span_ordering(&expr, &span_meta)?;
            Some(lower_expr(&expr, &row_fields, &ctx)?)
        }
        None => None,
    };

    let mut computed = Vec::with_capacity(rule.computed.len());
    let mut output_fields = row_fields.clone();
    for field in &rule.computed {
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
        reject_span_ordering(&expanded, &span_meta)?;
        let expr = lower_expr(&expanded, &output_fields, &ctx)?;
        output_fields.insert(field.name.clone());
        computed.push(ComputedField {
            name: field.name.clone(),
            expr,
        });
    }

    for meta in META_FIELDS {
        output_fields.remove(meta);
    }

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
        filter,
        computed,
        right_fields: right_fields.into_iter().collect(),
        fields: output_fields.into_iter().collect(),
    })
}

fn lower_union_derive(
    rule: &DeriveRuleAst,
    plans: &[SourcePlan],
    lowered: &[DerivedRule],
    defines: &DefineEnv,
    interner: &Interner,
) -> Result<DerivedRule, LowerError> {
    let base_all = find_fact_fields(plans, lowered, interner, &rule.left)?;
    let mut base_fields = base_all.clone();
    for meta in META_FIELDS {
        base_fields.remove(meta);
    }

    let mut unions = Vec::with_capacity(rule.unions.len());
    for union_ref in &rule.unions {
        let mut candidate = find_fact_fields(plans, lowered, interner, union_ref)?;
        for meta in META_FIELDS {
            candidate.remove(meta);
        }

        let missing: Vec<&str> = base_fields.difference(&candidate).map(String::as_str).collect();
        let extra: Vec<&str> = candidate.difference(&base_fields).map(String::as_str).collect();
        if !missing.is_empty() || !extra.is_empty() {
            let mut details = Vec::new();
            if !missing.is_empty() {
                details.push(format!("missing [{}]", missing.join(", ")));
            }
            if !extra.is_empty() {
                details.push(format!("extra [{}]", extra.join(", ")));
            }
            return Err(LowerError::new(
                format!(
                    "union input '{}.{}' does not match fields of '{}.{}': {}",
                    union_ref.source_name,
                    union_ref.fact_name,
                    rule.left.source_name,
                    rule.left.fact_name,
                    details.join(", ")
                ),
                union_ref.span,
            ));
        }

        unions.push((union_ref.source_name.clone(), union_ref.fact_name.clone()));
    }

    let (tokens, patterns) = (HashMap::new(), HashMap::new());
    let ctx = LowerCtx {
        custom_tokens: &tokens,
        pattern_indices: &patterns,
        pattern_decls: &[],
    };

    let span_meta = BTreeSet::from(["span".to_string()]);
    let filter = match &rule.filter {
        Some(expr) => {
            let expr = defines.expand_expr(expr)?;
            reject_scoped_pattern_ops(&expr)?;
            reject_span_ordering(&expr, &span_meta)?;
            Some(lower_expr(&expr, &base_all, &ctx)?)
        }
        None => None,
    };

    let mut computed = Vec::with_capacity(rule.computed.len());
    let mut output_fields = base_all;
    for field in &rule.computed {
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
        reject_span_ordering(&expanded, &span_meta)?;
        let expr = lower_expr(&expanded, &output_fields, &ctx)?;
        output_fields.insert(field.name.clone());
        computed.push(ComputedField {
            name: field.name.clone(),
            expr,
        });
    }

    for meta in META_FIELDS {
        output_fields.remove(meta);
    }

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
        filter,
        computed,
        right_fields: Vec::new(),
        fields: output_fields.into_iter().collect(),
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
    let mut lowered = Vec::with_capacity(query_asts.len());
    let (tokens, patterns) = (HashMap::new(), HashMap::new());
    let ctx = LowerCtx {
        custom_tokens: &tokens,
        pattern_indices: &patterns,
        pattern_decls: &[],
    };

    for rule in query_asts {
        let fields = find_fact_fields(plans, derived, interner, &rule.target)?;
        let allowed: BTreeSet<String> = fields
            .into_iter()
            .map(|field| format!("{}.{field}", rule.var))
            .collect();

        let fact_has_own_span = fact_declares_span(plans, interner, &rule.target);
        let filter = match &rule.filter {
            Some(expr) => {
                let expr = defines.expand_expr(expr)?;
                reject_scoped_pattern_ops(&expr)?;
                if !fact_has_own_span {
                    let span_meta = BTreeSet::from([format!("{}.span", rule.var)]);
                    reject_span_ordering(&expr, &span_meta)?;
                }
                let lowered_expr = lower_expr(&expr, &allowed, &ctx)?;
                validate_expr_cross_refs(&lowered_expr, plans, derived, interner)?;
                Some(lowered_expr)
            }
            None => None,
        };
        let message = MessageTemplate::compile(&rule.message.value, &allowed, rule.message.span)?;
        let why = match &rule.why {
            Some(why_lit) => Some(MessageTemplate::compile(&why_lit.value, &allowed, why_lit.span)?),
            None => None,
        };

        lowered.push(QueryRule {
            id: interner.intern(&rule.id),
            severity: rule.severity,
            var: rule.var.clone(),
            source: rule.target.source_name.clone(),
            fact: rule.target.fact_name.clone(),
            filter,
            message,
            why,
            tags: rule.tags.clone(),
        });
    }

    Ok(lowered)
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
        ExprAst::Quantify { target_span, .. } => Err(LowerError::new(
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
            for item in items {
                reject_scoped_pattern_ops(item)?;
            }
            Ok(())
        }
        ExprAst::Call { receiver, args, .. } => {
            reject_scoped_pattern_ops(receiver)?;
            for arg in args {
                reject_scoped_pattern_ops(arg)?;
            }
            Ok(())
        }
        ExprAst::CallDefine { args, .. } => {
            for arg in args {
                reject_scoped_pattern_ops(arg)?;
            }
            Ok(())
        }
        ExprAst::Resolve { text, .. } => reject_scoped_pattern_ops(text),
        ExprAst::Capture { .. }
        | ExprAst::String(_)
        | ExprAst::Int(_)
        | ExprAst::Bool(_)
        | ExprAst::Format { .. }
        | ExprAst::ExistsFact { .. }
        | ExprAst::CountFact { .. }
        | ExprAst::SumFact { .. }
        | ExprAst::LookupFact { .. } => Ok(()),
    }
}
