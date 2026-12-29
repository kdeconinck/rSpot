// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Evaluates cross-fact expressions (`exists`, `count`, `lookup`), deferred computed fields, and deferred rules.
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashSet};

use super::cross_fact_cache::{CrossFactCache, ResolveIndex, is_same_fact, value_to_key};
use super::derive::{evaluate_single_derive, evaluate_union_derive_moving};
use super::join::META_FIELDS;
use super::{EvalError, FactInstance};
use crate::{
    CrossEvalPlan, CrossEvalStep, CrossFactCtx, CrossFactQuery, DerivedJoinKind, DerivedRule, Diagnostic, EvalCtx,
    IgnoreRules, Interner, JoinRelation, ResolveQuery, SourcePlan, Value, WhereExpr, collect_expr_fact_refs,
};

/// Maximum recursion depth allowed while expanding nested holes in `resolve(...)`.
const MAX_RESOLVE_DEPTH: usize = 16;

/// Evaluates `exists <relation> Source.Fact [on (...)]` as a boolean value.
pub(crate) fn eval_cross_fact_exists(query: &CrossFactQuery, ctx: &EvalCtx<'_>) -> Result<Value, String> {
    let found = query_matches(query, ctx, |target_all, bucket, relation, current, same_kind| {
        if relation == JoinRelation::Matching {
            bucket
                .iter()
                .any(|&idx| !(same_kind && is_same_fact(current, &target_all[idx])))
        } else {
            bucket.iter().any(|&idx| {
                let cand = &target_all[idx];
                !(same_kind && cand.span == current.span) && positional_matches(relation, current, cand)
            })
        }
    })?;

    Ok(Value::Bool(found.unwrap_or(false)))
}

/// Parses a value as a strict signed decimal integer (matching both `Value::Int` and `int` capture strings).
pub(crate) fn parse_strict_int(value: &Value, field: &str) -> Result<i64, String> {
    match value {
        Value::Int(num) => Ok(*num),
        Value::Str(text) | Value::IntText(text) => {
            let digits = text.strip_prefix('-').unwrap_or(text);
            if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(format!("field '{field}' must be an integer for sum, got '{text}'"));
            }
            text.parse::<i64>()
                .map_err(|_| format!("integer overflow parsing field '{field}' ('{text}')"))
        }
        Value::Bool(flag) => Err(format!("field '{field}' must be an integer for sum, got '{flag}'")),
    }
}

/// Evaluates `sum(<relation> Source.Fact [on (...)], field)` as a checked integer total.
///
/// Excludes self when both sides refer to the same `Source.Fact` (matching `count` and `lookup`).
pub(crate) fn eval_cross_fact_sum(query: &CrossFactQuery, field: &str, ctx: &EvalCtx<'_>) -> Result<Value, String> {
    let total = query_matches(query, ctx, |target_all, bucket, relation, current, same_kind| {
        let mut acc: i64 = 0;

        for &idx in bucket {
            let cand = &target_all[idx];
            if relation == JoinRelation::Matching {
                if same_kind && is_same_fact(current, cand) {
                    continue;
                }
            } else if (same_kind && cand.span == current.span) || !positional_matches(relation, current, cand) {
                continue;
            }

            let val = cand.get(field).ok_or_else(|| {
                format!(
                    "missing field '{field}' on '{}.{}' ({}@line {})",
                    query.source, query.fact, cand.file_path, cand.line
                )
            })?;
            let num = parse_strict_int(&val, field)
                .map_err(|msg| format!("{msg} ({}@line {})", cand.file_path, cand.line))?;
            acc = acc.checked_add(num).ok_or_else(|| {
                format!(
                    "integer overflow summing '{field}' on '{}.{}' ({}@line {})",
                    query.source, query.fact, cand.file_path, cand.line
                )
            })?;
        }

        Ok::<i64, String>(acc)
    })?;

    match total {
        Some(res) => res.map(Value::Int),
        None => Ok(Value::Int(0)),
    }
}

/// Evaluates `count(<relation> Source.Fact [on (...)])` as an integer value.
pub(crate) fn eval_cross_fact_count(query: &CrossFactQuery, ctx: &EvalCtx<'_>) -> Result<Value, String> {
    let total = query_matches(query, ctx, |target_all, bucket, relation, current, same_kind| {
        if relation == JoinRelation::Matching {
            bucket
                .iter()
                .filter(|&&idx| !(same_kind && is_same_fact(current, &target_all[idx])))
                .count()
        } else {
            bucket
                .iter()
                .filter(|&&idx| {
                    let cand = &target_all[idx];
                    !(same_kind && cand.span == current.span) && positional_matches(relation, current, cand)
                })
                .count()
        }
    })?;

    Ok(Value::Int(total.unwrap_or(0) as i64))
}

/// Evaluates `lookup(<relation> Source.Fact [on (...)], field)` from the first matching target fact.
pub(crate) fn eval_cross_fact_lookup(query: &CrossFactQuery, field: &str, ctx: &EvalCtx<'_>) -> Result<Value, String> {
    let Some(cross) = ctx.cross_facts else {
        return Err("cross-fact expression cannot be evaluated without cross-source context".to_string());
    };
    let Some(target_all) = cross.facts_by_source.get(&query.source) else {
        return Ok(default_field_value(field));
    };

    let first_idx = query_matches(query, ctx, |target_all, bucket, relation, current, same_kind| {
        if relation == JoinRelation::Matching {
            bucket
                .iter()
                .copied()
                .find(|&idx| !(same_kind && is_same_fact(current, &target_all[idx])))
        } else {
            pick_nearest_positional(relation, target_all, bucket, current, same_kind)
        }
    })?
    .flatten();

    let Some(idx) = first_idx else {
        return Ok(default_field_value(field));
    };

    target_all[idx]
        .get(field)
        .ok_or_else(|| format!("missing field '{field}' on '{}.{}'", query.source, query.fact))
}

/// Evaluates `resolve(text, matching Source.Fact on (key), value[, open, close])` with bounded recursion,
/// doubled-delimiter escaping, and cycle detection.
pub(crate) fn eval_resolve(input: &str, query: &ResolveQuery, ctx: &EvalCtx<'_>) -> Result<Value, String> {
    let Some(cross) = ctx.cross_facts else {
        return Err("resolve expression cannot be evaluated without cross-source context".to_string());
    };
    let current = cross.current_fact;
    let same_kind = cross.current_source == query.source && current.fact_name == query.fact;

    let resolved = cross.cache.with_resolve_index(cross.facts_by_source, query, |index| {
        if matches!(index, ResolveIndex::HasMissingField) {
            let table = build_resolve_table(query, ctx)?;
            let mut active = Vec::new();
            return resolve_text(input, query, &|key| table.get(key).map(String::as_str), 0, &mut active);
        }

        let target_all = cross.facts_by_source.get(&query.source).map_or(&[][..], Vec::as_slice);
        let mut active = Vec::new();
        resolve_text(
            input,
            query,
            &|key| index.get(key, target_all, same_kind, current),
            0,
            &mut active,
        )
    })?;

    Ok(Value::Str(resolved))
}

fn build_resolve_table(query: &ResolveQuery, ctx: &EvalCtx<'_>) -> Result<BTreeMap<String, String>, String> {
    let Some(cross) = ctx.cross_facts else {
        return Err("resolve expression cannot be evaluated without cross-source context".to_string());
    };

    let Some(target_all) = cross.facts_by_source.get(&query.source) else {
        return Ok(BTreeMap::new());
    };

    let current = cross.current_fact;
    let same_kind = cross.current_source == query.source && current.fact_name == query.fact;

    let mut candidates: Vec<&FactInstance> = target_all
        .iter()
        .filter(|cand| cand.fact_name == query.fact)
        .filter(|cand| !(same_kind && cand.file_path == current.file_path && cand.span == current.span))
        .collect();

    // Sort deterministically so the first matching definition wins when duplicate keys exist.
    candidates.sort_by(|a, b| {
        a.file_path
            .cmp(&b.file_path)
            .then_with(|| a.span.start.cmp(&b.span.start))
    });

    let mut table = BTreeMap::new();
    for cand in candidates {
        let Some(key_val) = cand.get(&query.key) else {
            return Err(format!(
                "missing field '{}' on '{}.{}'",
                query.key, query.source, query.fact
            ));
        };
        let Some(value_val) = cand.get(&query.value) else {
            return Err(format!(
                "missing field '{}' on '{}.{}'",
                query.value, query.source, query.fact
            ));
        };

        table
            .entry(value_to_key(key_val))
            .or_insert_with(|| value_to_key(value_val));
    }

    Ok(table)
}

fn resolve_text<'a>(
    input: &str,
    query: &ResolveQuery,
    lookup: &impl Fn(&str) -> Option<&'a str>,
    depth: usize,
    active: &mut Vec<String>,
) -> Result<String, String> {
    let open = query.open.as_str();
    let close = query.close.as_str();
    let open_escaped = format!("{open}{open}");
    let close_escaped = format!("{close}{close}");
    let mut output = String::with_capacity(input.len());
    let mut cursor = 0;

    while cursor < input.len() {
        let rest = &input[cursor..];

        if rest.starts_with(&open_escaped) {
            output.push_str(open);
            cursor += open_escaped.len();
            continue;
        }

        if rest.starts_with(&close_escaped) {
            output.push_str(close);
            cursor += close_escaped.len();
            continue;
        }

        if let Some(after_open) = rest.strip_prefix(open) {
            let Some(end_rel) = after_open.find(close) else {
                output.push_str(rest);
                break;
            };

            let raw_hole = &after_open[..end_rel];
            cursor += open.len() + end_rel + close.len();
            match expand_resolve_hole(raw_hole, query, lookup, depth, active)? {
                Some(expanded) => output.push_str(&expanded),
                None => {
                    output.push_str(open);
                    output.push_str(raw_hole);
                    output.push_str(close);
                }
            }
            continue;
        }

        let Some(ch) = rest.chars().next() else {
            break;
        };
        output.push(ch);
        cursor += ch.len_utf8();
    }

    Ok(output)
}

fn expand_resolve_hole<'a>(
    raw_hole: &str,
    query: &ResolveQuery,
    lookup: &impl Fn(&str) -> Option<&'a str>,
    depth: usize,
    active: &mut Vec<String>,
) -> Result<Option<String>, String> {
    let key = raw_hole.trim();
    if key.is_empty() {
        return Ok(None);
    }

    if active.iter().any(|item| item == key) {
        return Err(format!("cyclic resolve dependency involving '{key}'"));
    }

    let Some(replacement) = lookup(key) else {
        return Ok(None);
    };

    if depth >= MAX_RESOLVE_DEPTH {
        return Err(format!(
            "resolve exceeded maximum depth of {MAX_RESOLVE_DEPTH} while expanding '{key}'"
        ));
    }

    active.push(key.to_string());
    let expanded = resolve_text(replacement, query, lookup, depth + 1, active)?;
    active.pop();

    Ok(Some(expanded))
}

fn default_field_value(field: &str) -> Value {
    if matches!(field, "line" | "end_line" | "start" | "end") {
        Value::Int(0)
    } else {
        Value::Str(String::new())
    }
}

fn query_matches<R>(
    query: &CrossFactQuery,
    ctx: &EvalCtx<'_>,
    visitor: impl FnOnce(&[FactInstance], &[usize], JoinRelation, &FactInstance, bool) -> R,
) -> Result<Option<R>, String> {
    let Some(cross) = ctx.cross_facts else {
        return Err("cross-fact expression cannot be evaluated without cross-source context".to_string());
    };

    let Some(target_all) = cross.facts_by_source.get(&query.source) else {
        return Ok(None);
    };

    let current = cross.current_fact;
    let same_kind = cross.current_source == query.source && current.fact_name == query.fact;

    if query.relation == JoinRelation::Matching {
        let mut left_key = Vec::with_capacity(query.on.len());
        for pair in &query.on {
            let val = lookup_left_key(&pair.left, ctx, current)
                .ok_or_else(|| format!("missing join key field '{}'", pair.left))?;
            left_key.push(value_to_key(val));
        }

        let result = cross
            .cache
            .with_matching_bucket(target_all, query, &left_key, |bucket| {
                visitor(target_all, bucket, query.relation, current, same_kind)
            });

        return Ok(Some(result));
    }

    let result = cross
        .cache
        .with_file_bucket(target_all, query, &current.file_path, |bucket| {
            visitor(target_all, bucket, query.relation, current, same_kind)
        });

    Ok(Some(result))
}

fn lookup_left_key(name: &str, ctx: &EvalCtx<'_>, current: &FactInstance) -> Option<Value> {
    if let Some(val) = ctx.values.and_then(|values| values.get(name)) {
        return Some(val.clone());
    }

    current.get(name)
}

fn positional_matches(relation: JoinRelation, current: &FactInstance, other: &FactInstance) -> bool {
    match relation {
        JoinRelation::Within => other.span.start <= current.span.start && current.span.end <= other.span.end,
        JoinRelation::Before => current.span.end <= other.span.start,
        JoinRelation::After => other.span.end <= current.span.start,
        JoinRelation::SameLine => current.line <= other.end_line && other.line <= current.end_line,
        JoinRelation::Adjacent => {
            current.end_line.checked_add(1) == Some(other.line) || other.end_line.checked_add(1) == Some(current.line)
        }
        JoinRelation::Matching => false,
    }
}

fn pick_nearest_positional(
    relation: JoinRelation,
    target_all: &[FactInstance],
    candidates: &[usize],
    current: &FactInstance,
    same_kind: bool,
) -> Option<usize> {
    let matching = candidates.iter().copied().filter(|&idx| {
        let cand = &target_all[idx];
        !(same_kind && cand.span == current.span) && positional_matches(relation, current, cand)
    });

    match relation {
        JoinRelation::Within => matching.min_by_key(|&idx| {
            let cand = &target_all[idx];
            (cand.span.end - cand.span.start, Reverse(cand.span.start))
        }),
        JoinRelation::Before => matching.min_by_key(|&idx| {
            let cand = &target_all[idx];
            (cand.span.start, cand.span.end)
        }),
        JoinRelation::After => matching.min_by_key(|&idx| {
            let cand = &target_all[idx];
            (Reverse(cand.span.end), Reverse(cand.span.start))
        }),
        JoinRelation::SameLine | JoinRelation::Adjacent => matching.into_iter().next(),
        JoinRelation::Matching => None,
    }
}

/// Evaluates deferred cross-fact computed fields and `derive` rules in unified topological order.
pub fn evaluate_cross_plan(
    cross_plan: &CrossEvalPlan,
    plans: &[SourcePlan],
    derives: &[DerivedRule],
    facts_by_source: &mut BTreeMap<String, Vec<FactInstance>>,
) -> Result<(), Vec<EvalError>> {
    evaluate_cross_plan_inner(cross_plan, plans, derives, facts_by_source, None)
}

/// Evaluates [`evaluate_cross_plan`] using `live_after_cross` to move dead pure-union inputs without cloning.
pub fn evaluate_cross_plan_with_liveness(
    cross_plan: &CrossEvalPlan,
    plans: &[SourcePlan],
    derives: &[DerivedRule],
    facts_by_source: &mut BTreeMap<String, Vec<FactInstance>>,
    live_after_cross: &HashSet<(String, String)>,
) -> Result<(), Vec<EvalError>> {
    evaluate_cross_plan_inner(cross_plan, plans, derives, facts_by_source, Some(live_after_cross))
}

fn evaluate_cross_plan_inner(
    cross_plan: &CrossEvalPlan,
    plans: &[SourcePlan],
    derives: &[DerivedRule],
    facts_by_source: &mut BTreeMap<String, Vec<FactInstance>>,
    live_after_cross: Option<&HashSet<(String, String)>>,
) -> Result<(), Vec<EvalError>> {
    let mut errors = Vec::new();
    let cache = CrossFactCache::new();

    for (step_idx, step) in cross_plan.steps.iter().enumerate() {
        match step {
            CrossEvalStep::FactField {
                source,
                fact,
                source_index,
                fact_index,
                field_index,
            } => {
                let computed = &plans[*source_index].facts[*fact_index].deferred_computed[*field_index];
                evaluate_deferred_field(source, fact, computed, facts_by_source, &cache, &mut errors);
                cache.invalidate_source(source);
            }
            CrossEvalStep::Derive(index) => {
                let rule = &derives[*index];
                let can_move = live_after_cross.is_some_and(|external| {
                    can_move_union_inputs(rule, &cross_plan.steps[step_idx + 1..], plans, derives, external)
                });
                let produced = if can_move {
                    cache.invalidate_source(&rule.left_source);
                    for (src, _) in &rule.unions {
                        cache.invalidate_source(src);
                    }
                    evaluate_union_derive_moving(rule, facts_by_source)
                } else {
                    evaluate_single_derive(rule, facts_by_source, &mut errors)
                };
                facts_by_source
                    .entry(rule.output_source.clone())
                    .or_default()
                    .extend(produced);
                cache.invalidate_source(&rule.output_source);
            }
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(())
}

fn can_move_union_inputs(
    rule: &DerivedRule,
    remaining_steps: &[CrossEvalStep],
    plans: &[SourcePlan],
    derives: &[DerivedRule],
    external_live: &HashSet<(String, String)>,
) -> bool {
    if rule.kind != DerivedJoinKind::Union || rule.filter.is_some() || !rule.computed.is_empty() {
        return false;
    }

    let mut inputs = HashSet::new();
    if !inputs.insert((rule.left_source.as_str(), rule.left_fact.as_str())) {
        return false;
    }
    for (src, fact) in &rule.unions {
        if !inputs.insert((src.as_str(), fact.as_str())) {
            return false;
        }
    }

    for &(src, fact) in &inputs {
        if external_live.contains(&(src.to_string(), fact.to_string())) {
            return false;
        }
    }

    let mut later_refs: HashSet<(String, String)> = HashSet::new();
    for step in remaining_steps {
        match step {
            CrossEvalStep::FactField {
                source,
                fact,
                source_index,
                fact_index,
                field_index,
            } => {
                later_refs.insert((source.clone(), fact.clone()));
                let computed = &plans[*source_index].facts[*fact_index].deferred_computed[*field_index];
                collect_expr_fact_refs(&computed.expr, &mut later_refs);
            }
            CrossEvalStep::Derive(index) => {
                let next = &derives[*index];
                later_refs.insert((next.left_source.clone(), next.left_fact.clone()));
                if !next.right_source.is_empty() {
                    later_refs.insert((next.right_source.clone(), next.right_fact.clone()));
                }
                for (src, fact) in &next.unions {
                    later_refs.insert((src.clone(), fact.clone()));
                }
                if let Some(filter) = &next.filter {
                    collect_expr_fact_refs(filter, &mut later_refs);
                }
                for computed in &next.computed {
                    collect_expr_fact_refs(&computed.expr, &mut later_refs);
                }
            }
        }
    }

    !inputs
        .iter()
        .any(|&(src, fact)| later_refs.contains(&(src.to_string(), fact.to_string())))
}

fn evaluate_deferred_field(
    source_name: &str,
    fact_name: &str,
    computed: &crate::ComputedField,
    facts_by_source: &mut BTreeMap<String, Vec<FactInstance>>,
    cache: &CrossFactCache,
    errors: &mut Vec<EvalError>,
) {
    let Some(source_facts) = facts_by_source.get(source_name) else {
        return;
    };

    let ctx = DeferredFieldCtx {
        source_name,
        fact_name,
        computed,
        source_facts,
        facts_by_source,
        cache,
    };
    let updates = compute_deferred_updates(&ctx, errors);
    if let Some(source_facts) = facts_by_source.get_mut(source_name) {
        for (idx, value) in updates {
            source_facts[idx].set_field(computed.name.clone(), value);
        }
    }
}

struct DeferredFieldCtx<'a> {
    source_name: &'a str,
    fact_name: &'a str,
    computed: &'a crate::ComputedField,
    source_facts: &'a [FactInstance],
    facts_by_source: &'a BTreeMap<String, Vec<FactInstance>>,
    cache: &'a CrossFactCache,
}

fn compute_deferred_updates(field_ctx: &DeferredFieldCtx<'_>, errors: &mut Vec<EvalError>) -> Vec<(usize, Value)> {
    let mut updates = Vec::new();
    let empty_caps = BTreeMap::new();
    let mut ref_set = std::collections::BTreeSet::new();
    let needed_refs: Option<Vec<String>> = field_ctx
        .computed
        .expr
        .collect_deferred_value_refs(&mut ref_set)
        .then(|| ref_set.into_iter().collect());
    let mut values = BTreeMap::new();

    for (idx, fact) in field_ctx.source_facts.iter().enumerate() {
        if fact.fact_name != field_ctx.fact_name {
            continue;
        }

        let eval_values = populate_deferred_values(fact, needed_refs.as_deref(), &mut values);
        let ctx = EvalCtx {
            captures: &empty_caps,
            values: eval_values,
            source: "",
            ignore: IgnoreRules::default(),
            patterns: &[],
            cross_facts: Some(CrossFactCtx {
                facts_by_source: field_ctx.facts_by_source,
                current_source: field_ctx.source_name,
                current_fact: fact,
                cache: field_ctx.cache,
            }),
        };

        match field_ctx.computed.expr.eval_with(ctx) {
            Ok(value) => updates.push((idx, value)),
            Err(message) => {
                errors.push(EvalError::for_subject(
                    fact.file_path.to_string(),
                    fact.span,
                    format!("{}.{}", field_ctx.fact_name, field_ctx.computed.name),
                    message,
                ));
            }
        }
    }

    updates
}

fn populate_deferred_values<'a>(
    fact: &FactInstance,
    needed_refs: Option<&[String]>,
    values: &'a mut BTreeMap<String, Value>,
) -> Option<&'a BTreeMap<String, Value>> {
    values.clear();

    match needed_refs {
        Some([]) => None,
        Some(refs) => {
            for name in refs {
                if let Some(val) = fact.get(name) {
                    values.insert(name.clone(), val);
                }
            }
            Some(values)
        }
        None => {
            for (name, val) in &fact.fields {
                values.insert(name.clone(), val.clone());
            }
            for meta in META_FIELDS {
                if let Some(val) = fact.get(meta) {
                    values.insert(meta.to_string(), val);
                }
            }
            Some(values)
        }
    }
}

/// Evaluates source-scoped `for each` rules that were deferred until cross-fact computed fields finished.
pub fn evaluate_deferred_fact_rules(
    plans: &[SourcePlan],
    interner: &Interner,
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
) -> Result<Vec<Diagnostic>, Vec<EvalError>> {
    let mut diagnostics = Vec::new();
    let mut errors = Vec::new();
    let empty_caps = BTreeMap::new();
    let cache = CrossFactCache::new();
    let env = DeferredRuleEnv {
        facts_by_source,
        cache: &cache,
        empty_caps: &empty_caps,
    };

    for plan in plans {
        let source_name = interner.resolve(plan.name);
        let Some(all_facts) = facts_by_source.get(source_name) else {
            continue;
        };

        for rule in plan.fact_rules.iter().filter(|rule| rule.deferred) {
            evaluate_single_deferred_rule(source_name, rule, all_facts, &env, &mut diagnostics, &mut errors);
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(diagnostics)
}

struct DeferredRuleEnv<'a> {
    facts_by_source: &'a BTreeMap<String, Vec<FactInstance>>,
    cache: &'a CrossFactCache,
    empty_caps: &'a BTreeMap<String, crate::Span>,
}

fn evaluate_single_deferred_rule(
    source_name: &str,
    rule: &crate::FactRule,
    all_facts: &[FactInstance],
    env: &DeferredRuleEnv<'_>,
    diagnostics: &mut Vec<Diagnostic>,
    errors: &mut Vec<EvalError>,
) {
    let mut matching: Vec<&FactInstance> = all_facts
        .iter()
        .filter(|fact| fact.fact_name == rule.fact_name && !rule.is_excluded(&fact.file_path))
        .collect();
    matching.sort_by(|a, b| {
        a.file_path
            .cmp(&b.file_path)
            .then_with(|| a.span.start.cmp(&b.span.start))
    });

    for fact in matching {
        let values = collect_deferred_rule_values(&rule.var, fact);
        if let Some(filter) = &rule.filter
            && !deferred_filter_matches(source_name, rule, fact, filter, &values, env, errors)
        {
            continue;
        }

        diagnostics.push(Diagnostic {
            rule_id: rule.id,
            severity: rule.severity,
            location: Some(crate::DiagnosticLocation {
                source: fact.source_id,
                span: fact.span,
            }),
            message: rule.message.render_values(&values),
            why: rule.why.as_ref().map(|tpl| tpl.render_values(&values)),
        });
    }
}

fn collect_deferred_rule_values(var: &str, fact: &FactInstance) -> BTreeMap<String, Value> {
    let mut values = BTreeMap::new();
    for meta in META_FIELDS {
        if let Some(val) = fact.get(meta) {
            values.insert(format!("{var}.{meta}"), val);
        }
    }
    for (name, val) in &fact.fields {
        values.insert(format!("{var}.{name}"), val.clone());
    }

    values
}

fn deferred_filter_matches(
    source_name: &str,
    rule: &crate::FactRule,
    fact: &FactInstance,
    filter: &WhereExpr,
    values: &BTreeMap<String, Value>,
    env: &DeferredRuleEnv<'_>,
    errors: &mut Vec<EvalError>,
) -> bool {
    let ctx = EvalCtx {
        captures: env.empty_caps,
        values: Some(values),
        source: "",
        ignore: IgnoreRules::default(),
        patterns: &[],
        cross_facts: Some(CrossFactCtx {
            facts_by_source: env.facts_by_source,
            current_source: source_name,
            current_fact: fact,
            cache: env.cache,
        }),
    };

    match filter.try_matches_with(ctx) {
        Ok(passed) => passed,
        Err(message) => {
            errors.push(EvalError::for_rule(
                fact.file_path.to_string(),
                fact.span,
                rule.id,
                message,
            ));
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{evaluate_cross_plan, evaluate_deferred_fact_rules};
    use crate::{
        Diagnostic, Interner, SourceTable, Value, evaluate_queries, evaluate_unique, extract_facts,
        lower_cross_fact_plan, lower_derived_rules, lower_query_rules, lower_source, parse_definition_file,
    };

    struct RunResult {
        facts: BTreeMap<String, Vec<crate::FactInstance>>,
        diagnostics: Vec<Diagnostic>,
        interner: Interner,
    }

    fn run_suite(definition: &str, files: &[(&str, &str)]) -> RunResult {
        let parsed = parse_definition_file(definition).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();
        let derives = lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
        let cross_plan = lower_cross_fact_plan(&plans, &derives, &interner).unwrap();
        let queries = lower_query_rules(&parsed.query_rules, &plans, &derives, &mut interner).unwrap();

        let mut sources = SourceTable::new();
        for (path, text) in files {
            sources.add(*path, *text);
        }

        let mut facts = BTreeMap::new();
        for plan in &plans {
            let name = interner.resolve(plan.name).to_string();
            let mut extracted = Vec::new();
            for file in sources.iter().filter(|file| plan.matches_path(file.path())) {
                extracted.extend(extract_facts(plan, file).unwrap());
            }
            facts.insert(name, extracted);
        }

        evaluate_cross_plan(&cross_plan, &plans, &derives, &mut facts).unwrap();

        let mut diagnostics = evaluate_deferred_fact_rules(&plans, &interner, &facts).unwrap();
        for plan in &plans {
            if !plan.unique_rules.is_empty() {
                let name = interner.resolve(plan.name);
                diagnostics.extend(evaluate_unique(plan, &facts[name]).unwrap());
            }
        }
        diagnostics.extend(evaluate_queries(&queries, &facts).unwrap());

        RunResult {
            facts,
            diagnostics,
            interner,
        }
    }

    fn compile_err(definition: &str) -> String {
        let parsed = parse_definition_file(definition).unwrap();
        let mut interner = Interner::new();
        let mut plans = Vec::new();
        for src in parsed.all_sources() {
            match lower_source(src, &mut interner) {
                Ok(plan) => plans.push(plan),
                Err(err) => return err.message,
            }
        }
        let derives = match lower_derived_rules(&parsed.derive_rules, &plans, &interner) {
            Ok(derives) => derives,
            Err(err) => return err.message,
        };
        if let Err(err) = lower_cross_fact_plan(&plans, &derives, &interner) {
            return err.message;
        }
        if let Err(err) = lower_query_rules(&parsed.query_rules, &plans, &derives, &mut interner) {
            return err.message;
        }
        if let Err(err) = crate::lower_join_rules_with_derived(&parsed.join_rules, &plans, &derives, &mut interner) {
            return err.message;
        }
        if let Err(err) = crate::lower_group_rules_with_derived(&parsed.group_rules, &plans, &derives, &mut interner) {
            return err.message;
        }
        panic!("expected a lowering error");
    }

    #[test]
    fn evaluate_cross_plan_exists_matching_sets_bool_across_sources() {
        // Arrange.
        let def = r#"
source Routes from "**/*.api" {
  fact Route match verb:ident path:ident {
    has_doc = exists matching Docs.Doc on (verb, path)
  }
}
source Docs from "**/*.md" {
  fact Doc match verb:ident path:ident
}
"#;

        // Act.
        let out = run_suite(
            def,
            &[("routes.api", "GET users\nPOST orders"), ("docs.md", "GET users")],
        );
        let routes = &out.facts["Routes"];

        // Assert.
        assert_eq!(
            (routes[0].get("has_doc"), routes[1].get("has_doc")),
            (Some(Value::Bool(true)), Some(Value::Bool(false)))
        );
    }

    #[test]
    fn evaluate_cross_plan_count_matching_counts_all_matching_facts() {
        // Arrange.
        let def = r#"
source Routes from "**/*.api" {
  fact Route match path:ident {
    doc_count = count(matching Docs.Doc on (path))
  }
}
source Docs from "**/*.md" {
  fact Doc match path:ident tag:ident
}
"#;

        // Act.
        let out = run_suite(
            def,
            &[
                ("routes.api", "users\norders\nhealth"),
                ("docs.md", "users v1\nusers v2\norders v1"),
            ],
        );
        let routes = &out.facts["Routes"];

        // Assert.
        assert_eq!(
            (
                routes[0].get("doc_count"),
                routes[1].get("doc_count"),
                routes[2].get("doc_count"),
            ),
            (Some(Value::Int(2)), Some(Value::Int(1)), Some(Value::Int(0)))
        );
    }

    #[test]
    fn evaluate_cross_plan_lookup_matching_reads_renamed_key_and_chains_computed_field() {
        // Arrange.
        let def = r#"
source Routes from "**/*.api" {
  fact Route match path:ident handler:ident {
    service = lookup(matching Handlers.Handler on (handler == name), service).lower()
    is_legacy = lookup(matching Services.Service on (service == name), owner) == "legacy"
    missing_line = lookup(matching Services.Service on (service == name), line)
  }
}
source Handlers from "**/*.cs" {
  fact Handler match name:ident service:ident
}
source Services from "**/*.svc" {
  fact Service match name:ident owner:ident
}
"#;

        // Act.
        let out = run_suite(
            def,
            &[
                ("routes.api", "users GetUsers\nhealth Ping"),
                ("handlers.cs", "GetUsers Billing"),
                ("services.svc", "billing legacy"),
            ],
        );
        let routes = &out.facts["Routes"];

        // Assert.
        assert_eq!(
            (
                routes[0].get("service"),
                routes[0].get("is_legacy"),
                routes[0].get("missing_line"),
                routes[1].get("service"),
                routes[1].get("is_legacy"),
                routes[1].get("missing_line"),
            ),
            (
                Some(Value::Str("billing".to_string())),
                Some(Value::Bool(true)),
                Some(Value::Int(1)),
                Some(Value::Str(String::new())),
                Some(Value::Bool(false)),
                Some(Value::Int(0)),
            )
        );
    }

    #[test]
    fn evaluate_cross_plan_lookup_within_picks_innermost_container_in_same_file() {
        // Arrange.
        let def = r#"
source Code from "**/*.txt" {
  fact Block match "block" name:ident braces
  fact Call match "call" id:ident {
    enclosing = lookup(within Code.Block, name)
    in_block = exists within Code.Block
  }
}
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();
        let derives = lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
        let cross_plan = lower_cross_fact_plan(&plans, &derives, &interner).unwrap();

        let make = |name: &str, path: &str, start: u32, end: u32, field: (&str, &str)| {
            let fields = vec![(field.0.to_string(), Value::Str(field.1.to_string()))];
            crate::FactInstance {
                fact_name: name.to_string(),
                source_id: crate::SourceId(0),
                file_path: path.into(),
                file_dir: "".into(),
                file_name: path.into(),
                file_ext: "txt".into(),
                line: 1,
                end_line: 1,
                span: crate::Span::new(start, end),
                fields,
            }
        };

        let mut facts = BTreeMap::new();
        facts.insert(
            "Code".to_string(),
            vec![
                make("Block", "a.txt", 0, 100, ("name", "outer")),
                make("Block", "a.txt", 20, 60, ("name", "inner")),
                make("Call", "a.txt", 30, 40, ("id", "one")),
                make("Call", "a.txt", 110, 120, ("id", "two")),
                make("Call", "b.txt", 30, 40, ("id", "three")),
            ],
        );

        // Act.
        evaluate_cross_plan(&cross_plan, &plans, &derives, &mut facts).unwrap();
        let calls: Vec<_> = facts["Code"].iter().filter(|fact| fact.fact_name == "Call").collect();

        // Assert.
        assert_eq!(
            (
                calls[0].get("enclosing"),
                calls[0].get("in_block"),
                calls[1].get("enclosing"),
                calls[1].get("in_block"),
                calls[2].get("enclosing"),
            ),
            (
                Some(Value::Str("inner".to_string())),
                Some(Value::Bool(true)),
                Some(Value::Str(String::new())),
                Some(Value::Bool(false)),
                Some(Value::Str(String::new())),
            )
        );
    }

    #[test]
    fn evaluate_cross_plan_positional_relations_resolve_nearest_neighbors() {
        // Arrange.
        let def = r##"
source Code from "**/*.txt" {
  fact Tag match "#" name:ident
  fact Item match "item" id:ident {
    prev_tag = lookup(after Code.Tag, name)
    next_tag = lookup(before Code.Tag, name)
    same_line_tag = lookup(same line as Code.Tag, name)
    adj_tag = lookup(adjacent to Code.Tag, name)
  }
}
"##;

        // Act.
        let out = run_suite(def, &[("a.txt", "#first\n#second\nitem x #inline\n#after")]);
        let item = out.facts["Code"].iter().find(|fact| fact.fact_name == "Item").unwrap();

        // Assert.
        assert_eq!(
            (
                item.get("prev_tag"),
                item.get("next_tag"),
                item.get("same_line_tag"),
                item.get("adj_tag"),
            ),
            (
                Some(Value::Str("second".to_string())),
                Some(Value::Str("inline".to_string())),
                Some(Value::Str("inline".to_string())),
                Some(Value::Str("second".to_string())),
            )
        );
    }

    #[test]
    fn evaluate_cross_plan_same_fact_query_excludes_self() {
        // Arrange.
        let def = r#"
source Items from "**/*.txt" {
  fact Item match name:ident {
    dup_count = count(matching Items.Item on (name))
    has_dup = exists matching Items.Item on (name)
  }
}
"#;

        // Act.
        let out = run_suite(def, &[("items.txt", "alpha beta alpha")]);
        let items = &out.facts["Items"];

        // Assert.
        assert_eq!(
            (
                items[0].get("dup_count"),
                items[0].get("has_dup"),
                items[1].get("dup_count"),
                items[1].get("has_dup"),
            ),
            (
                Some(Value::Int(1)),
                Some(Value::Bool(true)),
                Some(Value::Int(0)),
                Some(Value::Bool(false)),
            )
        );
    }

    #[test]
    fn evaluate_cross_plan_with_liveness_moves_dead_union_inputs() {
        // Arrange.
        let def = r#"
source Code from "**/*.txt" {
  fact One match "a" name:ident
  fact Two match "b" name:ident
}
derive Code.All from Code.One union Code.Two
"#;
        let parsed = crate::parse_definition_file(def).unwrap();
        let mut interner = crate::Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| crate::lower_source(src, &mut interner).unwrap())
            .collect();
        let derives = crate::lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
        let cross_plan = crate::lower_cross_fact_plan(&plans, &derives, &interner).unwrap();
        let mut table = crate::SourceTable::new();
        let id = table.add("f.txt", "a x b y");
        let mut facts = BTreeMap::from([(
            "Code".to_string(),
            crate::extract_facts(&plans[0], table.get(id)).unwrap(),
        )]);
        let live = std::collections::HashSet::new();

        // Act.
        super::evaluate_cross_plan_with_liveness(&cross_plan, &plans, &derives, &mut facts, &live).unwrap();
        let names: Vec<&str> = facts["Code"].iter().map(|fact| fact.fact_name.as_str()).collect();

        // Assert.
        assert_eq!(names, vec!["All", "All"]);
    }

    #[test]
    fn evaluate_cross_plan_with_liveness_preserves_live_union_inputs() {
        // Arrange.
        let def = r#"
source Code from "**/*.txt" {
  fact One match "a" name:ident
  fact Two match "b" name:ident
}
derive Code.All from Code.One union Code.Two
"#;
        let parsed = crate::parse_definition_file(def).unwrap();
        let mut interner = crate::Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| crate::lower_source(src, &mut interner).unwrap())
            .collect();
        let derives = crate::lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
        let cross_plan = crate::lower_cross_fact_plan(&plans, &derives, &interner).unwrap();
        let mut table = crate::SourceTable::new();
        let id = table.add("f.txt", "a x b y");
        let mut facts = BTreeMap::from([(
            "Code".to_string(),
            crate::extract_facts(&plans[0], table.get(id)).unwrap(),
        )]);
        let live = std::collections::HashSet::from([("Code".to_string(), "One".to_string())]);

        // Act.
        super::evaluate_cross_plan_with_liveness(&cross_plan, &plans, &derives, &mut facts, &live).unwrap();
        let names: Vec<&str> = facts["Code"].iter().map(|fact| fact.fact_name.as_str()).collect();

        // Assert.
        assert_eq!(names, vec!["One", "Two", "All", "All"]);
    }

    #[test]
    fn evaluate_cross_plan_lookup_matching_picks_first_sorted_and_excludes_self() {
        // Arrange.
        let def = r#"
source Items from "**/*.txt" {
  fact Item match name:ident val:ident {
    other = lookup(matching Items.Item on (name), val)
  }
}
"#;

        // Act.
        let out = run_suite(
            def,
            &[("b.txt", "k from_b"), ("a.txt", "k from_a"), ("c.txt", "k from_c")],
        );
        let items = &out.facts["Items"];
        let by_file = |path: &str| {
            items
                .iter()
                .find(|fact| &*fact.file_path == path)
                .and_then(|fact| fact.get("other"))
        };

        // Assert.
        assert_eq!(
            (by_file("a.txt"), by_file("b.txt"), by_file("c.txt")),
            (
                Some(Value::Str("from_b".to_string())),
                Some(Value::Str("from_a".to_string())),
                Some(Value::Str("from_a".to_string())),
            )
        );
    }

    #[test]
    fn evaluate_cross_plan_lookup_matching_skips_target_missing_right_key_field() {
        // Arrange.
        let def = r#"
source Routes from "**/*.api" {
  fact Route match key:ident {
    found = exists matching Docs.Doc on (key)
  }
}
source Docs from "**/*.md" {
  fact Doc match key:ident
}
"#;
        let parsed = crate::parse_definition_file(def).unwrap();
        let mut interner = crate::Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| crate::lower_source(src, &mut interner).unwrap())
            .collect();
        let derives = crate::lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
        let cross_plan = crate::lower_cross_fact_plan(&plans, &derives, &interner).unwrap();

        let route = crate::FactInstance {
            fact_name: "Route".to_string(),
            source_id: crate::SourceId(0),
            file_path: "r.api".into(),
            file_dir: "".into(),
            file_name: "r.api".into(),
            file_ext: "api".into(),
            line: 1,
            end_line: 1,
            span: crate::Span::new(0, 1),
            fields: vec![("key".to_string(), Value::Str("a".to_string()))],
        };
        let incomplete_doc = crate::FactInstance {
            fact_name: "Doc".to_string(),
            source_id: crate::SourceId(1),
            file_path: "d.md".into(),
            file_dir: "".into(),
            file_name: "d.md".into(),
            file_ext: "md".into(),
            line: 1,
            end_line: 1,
            span: crate::Span::new(0, 1),
            fields: Vec::new(),
        };
        let mut facts = BTreeMap::from([
            ("Routes".to_string(), vec![route]),
            ("Docs".to_string(), vec![incomplete_doc]),
        ]);

        // Act.
        evaluate_cross_plan(&cross_plan, &plans, &derives, &mut facts).unwrap();

        // Assert.
        assert_eq!(facts["Routes"][0].get("found"), Some(Value::Bool(false)));
    }

    #[test]
    fn evaluate_cross_plan_deferred_source_fact_rule_and_unique_use_cross_computed_fields() {
        // Arrange.
        let def = r#"
source Routes from "**/*.api" {
  fact Route match verb:ident path:ident {
    has_doc = exists matching Docs.Doc on (verb, path)
    owner = lookup(matching Docs.Doc on (verb, path), owner)
  }
  warn UNDOCUMENTED for each r in Route where !r.has_doc message "Undocumented {r.verb} {r.path}."
  error DUP_OWNER unique Route by (owner) message "Duplicate owner {owner}."
}
source Docs from "**/*.md" {
  fact Doc match verb:ident path:ident owner:ident
}
"#;

        // Act.
        let out = run_suite(
            def,
            &[
                ("routes.api", "GET users\nPOST orders\nDELETE temp"),
                ("docs.md", "GET users teamA\nPOST orders teamA"),
            ],
        );
        let ids: Vec<_> = out
            .diagnostics
            .iter()
            .map(|diag| out.interner.resolve(diag.rule_id).to_string())
            .collect();

        // Assert.
        assert_eq!(ids, vec!["UNDOCUMENTED", "DUP_OWNER"]);
    }

    #[test]
    fn evaluate_cross_plan_cross_fact_exprs_work_in_derive_and_top_level_query() {
        // Arrange.
        let def = r#"
source Routes from "**/*.api" {
  fact Route match path:ident handler:ident
}
source Handlers from "**/*.cs" {
  fact Handler match name:ident service:ident
}
source Docs from "**/*.md" {
  fact Doc match path:ident
}
derive Flow.RouteHandler from Routes.Route
  join Handlers.Handler as h on (handler == name) {
    documented = exists matching Docs.Doc on (path)
  }
warn MISSING_DOC
  for each r in Flow.RouteHandler
  where !exists matching Docs.Doc on (r.path == path)
  message "Missing doc for {r.path}."
"#;

        // Act.
        let out = run_suite(
            def,
            &[
                ("routes.api", "users GetUsers\norders GetOrders"),
                ("handlers.cs", "GetUsers billing\nGetOrders billing"),
                ("docs.md", "users"),
            ],
        );
        let derived = &out.facts["Flow"];

        // Assert.
        assert_eq!(
            (
                derived[0].get("documented"),
                derived[1].get("documented"),
                out.diagnostics.len(),
                out.diagnostics[0].message.as_str(),
            ),
            (
                Some(Value::Bool(true)),
                Some(Value::Bool(false)),
                1,
                "Missing doc for orders.",
            )
        );
    }

    #[test]
    fn lower_cross_fact_plan_rejects_cyclic_computed_fields() {
        // Arrange.
        let def = r#"
source A from "**/*.a" {
  fact Foo match name:ident {
    x = lookup(matching B.Bar on (name), y)
  }
}
source B from "**/*.b" {
  fact Bar match name:ident {
    y = lookup(matching A.Foo on (name), x)
  }
}
"#;

        // Act.
        let err = compile_err(def);

        // Assert.
        assert!(
            err.contains("cyclic cross-fact computed field dependency"),
            "got: {err}"
        );
    }

    #[test]
    fn lower_cross_fact_plan_rejects_unknown_lookup_field() {
        // Arrange.
        let def = r#"
source Routes from "**/*.api" {
  fact Route match path:ident {
    owner = lookup(matching Docs.Doc on (path), missing)
  }
}
source Docs from "**/*.md" {
  fact Doc match path:ident
}
"#;

        // Act.
        let err = compile_err(def);

        // Assert.
        assert!(err.contains("unknown field 'missing' on 'Docs.Doc'"), "got: {err}");
    }

    #[test]
    fn lower_cross_fact_plan_rejects_unknown_right_join_key() {
        // Arrange.
        let def = r#"
source Routes from "**/*.api" {
  fact Route match path:ident {
    ok = exists matching Docs.Doc on (path == route)
  }
}
source Docs from "**/*.md" {
  fact Doc match path:ident
}
"#;

        // Act.
        let err = compile_err(def);

        // Assert.
        assert!(err.contains("unknown join key 'route' on 'Docs.Doc'"), "got: {err}");
    }

    #[test]
    fn lower_cross_fact_plan_rejects_unknown_target_fact() {
        // Arrange.
        let def = r#"
source Routes from "**/*.api" {
  fact Route match path:ident {
    ok = exists matching Docs.Missing on (path)
  }
}
source Docs from "**/*.md" {
  fact Doc match path:ident
}
"#;

        // Act.
        let err = compile_err(def);

        // Assert.
        assert!(err.contains("unknown fact 'Docs.Missing'"), "got: {err}");
    }

    #[test]
    fn lower_source_rejects_cross_fact_expr_in_forbid_rule() {
        // Arrange.
        let def = r#"
source Routes from "**/*.api" {
  fact Route match path:ident
  warn BAD forbid path:ident where exists matching Routes.Route on (path) message "no"
}
"#;

        // Act.
        let err = compile_err(def);

        // Assert.
        assert!(
            err.contains("cross-fact expressions cannot be used in a 'forbid' rule"),
            "got: {err}"
        );
    }

    #[test]
    fn lower_source_rejects_cross_fact_expr_in_group_rule() {
        // Arrange.
        let def = r#"
source Routes from "**/*.api" {
  fact Route match path:ident
}
warn BAD
  group Routes.Route by (path)
  where count(matching Routes.Route on (path)) > 0
  message "no"
"#;

        // Act.
        let err = compile_err(def);

        // Assert.
        assert!(
            err.contains("cross-fact expressions cannot be used in a 'group' rule"),
            "got: {err}"
        );
    }

    #[test]
    fn lower_source_rejects_scoped_pattern_op_in_cross_fact_computed_field() {
        // Arrange.
        let def = r#"
source Routes from "**/*.api" {
  fact Route match path:ident body:braces {
    flag = exists matching Docs.Doc on (path) && (body contains "auth")
  }
}
source Docs from "**/*.md" {
  fact Doc match path:ident
}
"#;

        // Act.
        let err = compile_err(def);

        // Assert.
        assert!(err.contains("'contains' cannot be used"), "got: {err}");
    }

    fn run_suite_err(definition: &str, files: &[(&str, &str)]) -> String {
        let parsed = parse_definition_file(definition).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();
        let derives = lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
        let cross_plan = lower_cross_fact_plan(&plans, &derives, &interner).unwrap();

        let mut sources = SourceTable::new();
        for (path, text) in files {
            sources.add(*path, *text);
        }

        let mut facts = BTreeMap::new();
        for plan in &plans {
            let name = interner.resolve(plan.name).to_string();
            let mut extracted = Vec::new();
            for file in sources.iter().filter(|file| plan.matches_path(file.path())) {
                extracted.extend(extract_facts(plan, file).unwrap());
            }
            facts.insert(name, extracted);
        }

        let errs = evaluate_cross_plan(&cross_plan, &plans, &derives, &mut facts).unwrap_err();
        errs[0].message.clone()
    }

    #[test]
    fn evaluate_concat_joins_computed_and_literal_strings() {
        // Arrange.
        let def = r#"
source Api from "**/*.api" {
  fact Route match prefix:ident path:ident {
    full = prefix + "/" + path
  }
}
"#;

        // Act.
        let res = run_suite(def, &[("a.api", "v1 tags")]);

        // Assert.
        assert_eq!(res.facts["Api"][0].get("full"), Some(Value::Str("v1/tags".to_string())));
    }

    #[test]
    fn evaluate_concat_works_in_for_each_comparison() {
        // Arrange.
        let def = r#"
source Api from "**/*.api" {
  fact Route match prefix:ident path:ident
}
warn HIT
  for each r in Api.Route
  where r.prefix + "/" + r.path == "v1/tags"
  message "hit"
"#;

        // Act.
        let res = run_suite(def, &[("a.api", "v1 tags")]);

        // Assert.
        assert_eq!(res.diagnostics.len(), 1);
    }

    #[test]
    fn evaluate_format_renders_placeholders_and_method_calls() {
        // Arrange.
        let def = r#"
source Api from "**/*.api" {
  fact Route match prefix:ident path:str {
    full = format("{prefix}/{path.unquote().lower()}")
  }
}
"#;

        // Act.
        let res = run_suite(def, &[("a.api", "v1 \"Tags\"")]);

        // Assert.
        assert_eq!(res.facts["Api"][0].get("full"), Some(Value::Str("v1/tags".to_string())));
    }

    #[test]
    fn evaluate_format_preserves_escaped_braces() {
        // Arrange.
        let def = r#"
source Api from "**/*.api" {
  fact Route match prefix:ident param:ident {
    full = format("/{prefix}/{{{param}}}")
  }
}
"#;

        // Act.
        let res = run_suite(def, &[("a.api", "tags tagId")]);

        // Assert.
        assert_eq!(
            res.facts["Api"][0].get("full"),
            Some(Value::Str("/tags/{tagId}".to_string()))
        );
    }

    #[test]
    fn evaluate_format_leaves_plain_string_braces_literal() {
        // Arrange.
        let def = r#"
source Api from "**/*.api" {
  fact Route match prefix:ident {
    pattern = "{resourceType}/{resourceId}/versions"
  }
}
"#;

        // Act.
        let res = run_suite(def, &[("a.api", "tags")]);

        // Assert.
        assert_eq!(
            res.facts["Api"][0].get("pattern"),
            Some(Value::Str("{resourceType}/{resourceId}/versions".to_string()))
        );
    }

    #[test]
    fn evaluate_format_orders_deferred_computed_field_dependency() {
        // Arrange.
        let def = r#"
source Code from "**/*.cs" {
  fact Constant match name:ident "=" raw:str {
    value = raw.unquote()
  }
  fact Route match prefix:ident path:str {
    resolved = resolve(path.unquote(), matching Code.Constant on (name), value)
    full = format("/{prefix}/{resolved}")
  }
}
"#;
        let files = [("a.cs", "Seg = \"tags\"\nv1 \"{Seg}\"")];

        // Act.
        let res = run_suite(def, &files);
        let route = res.facts["Code"].iter().find(|f| f.fact_name == "Route").unwrap();

        // Assert.
        assert_eq!(route.get("full"), Some(Value::Str("/v1/tags".to_string())));
    }

    #[test]
    fn lower_source_format_rejects_unknown_placeholder() {
        // Arrange.
        let def = r#"
source Api from "**/*.api" {
  fact Route match prefix:ident {
    full = format("{missing}")
  }
}
"#;

        // Act.
        let err = compile_err(def);

        // Assert.
        assert!(err.contains("unknown placeholder '{missing}'"), "got: {err}");
    }

    #[test]
    fn evaluate_resolve_expands_escaped_and_interpolated_csharp_route() {
        // Arrange.
        let def = r#"
source Code from "**/*.txt" {
  token dotted = ('a'..'z' | 'A'..'Z' | '0'..'9' | '_' | '.')+
  fact Constant match "const" name:dotted "=" raw:str {
    value = raw.unquote()
  }
  fact Route match "route" path:str {
    resolved = resolve(path.unquote(), matching Code.Constant on (name), value)
  }
}
"#;
        let input = concat!(
            "const TagsRoutingModule.ResourcePathSegment = \"tags\"\n",
            "const tagIdRouteParameter = \"tagId\"\n",
            "route \"/{TagsRoutingModule.ResourcePathSegment}/{{{tagIdRouteParameter}}}\"\n",
        );

        // Act.
        let res = run_suite(def, &[("routes.txt", input)]);
        let route = res.facts["Code"].iter().find(|f| f.fact_name == "Route").unwrap();

        // Assert.
        assert_eq!(route.get("resolved"), Some(Value::Str("/tags/{tagId}".to_string())));
    }

    #[test]
    fn evaluate_resolve_expands_nested_constants_and_keeps_unknown_holes() {
        // Arrange.
        let def = r#"
source Code from "**/*.txt" {
  fact Constant match "const" name:ident "=" raw:str {
    value = raw.unquote()
  }
  fact Route match "route" path:str {
    resolved = resolve(path.unquote(), matching Code.Constant on (name), value)
  }
}
"#;
        let input = concat!(
            "const ResourcePathSegment = \"tags\"\n",
            "const versionRoute = \"{ResourcePathSegment}/{resourceType}/{resourceId}/versions\"\n",
            "route \"/{versionRoute}\"\n",
        );

        // Act.
        let res = run_suite(def, &[("routes.txt", input)]);
        let route = res.facts["Code"].iter().find(|f| f.fact_name == "Route").unwrap();

        // Assert.
        assert_eq!(
            route.get("resolved"),
            Some(Value::Str("/tags/{resourceType}/{resourceId}/versions".to_string()))
        );
    }

    #[test]
    fn evaluate_resolve_allows_repeated_and_diamond_references() {
        // Arrange.
        let def = r#"
source Code from "**/*.txt" {
  fact Constant match "const" name:ident "=" raw:str {
    value = raw.unquote()
  }
  fact Route match "route" path:str {
    resolved = resolve(path.unquote(), matching Code.Constant on (name), value)
  }
}
"#;
        let input = "const a = \"x\"\nconst b = \"{a}/y\"\nroute \"/{a}/{b}\"\n";

        // Act.
        let res = run_suite(def, &[("routes.txt", input)]);
        let route = res.facts["Code"].iter().find(|f| f.fact_name == "Route").unwrap();

        // Assert.
        assert_eq!(route.get("resolved"), Some(Value::Str("/x/x/y".to_string())));
    }

    #[test]
    fn evaluate_resolve_supports_custom_delimiters() {
        // Arrange.
        let def = r#"
source Vars from "**/*.txt" {
  fact Var match "var" name:ident "=" raw:str {
    value = raw.unquote()
  }
  fact Path match "path" raw:str {
    resolved = resolve(raw.unquote(), matching Vars.Var on (name), value, "${", "}")
  }
}
"#;
        let input = "var base = \"api\"\npath \"/${base}/${${lit}}\"\n";

        // Act.
        let res = run_suite(def, &[("vars.txt", input)]);
        let path = res.facts["Vars"].iter().find(|f| f.fact_name == "Path").unwrap();

        // Assert.
        assert_eq!(path.get("resolved"), Some(Value::Str("/api/${lit}".to_string())));
    }

    #[test]
    fn evaluate_resolve_detects_cyclic_reference() {
        // Arrange.
        let def = r#"
source Code from "**/*.txt" {
  fact Constant match "const" name:ident "=" raw:str {
    value = raw.unquote()
  }
  fact Route match "route" path:str {
    resolved = resolve(path.unquote(), matching Code.Constant on (name), value)
  }
}
"#;
        let input = "const a = \"{b}\"\nconst b = \"{a}\"\nroute \"{a}\"\n";

        // Act.
        let err = run_suite_err(def, &[("cycle.txt", input)]);

        // Assert.
        assert!(err.contains("cyclic resolve dependency involving 'a'"), "got: {err}");
    }

    #[test]
    fn evaluate_resolve_enforces_max_depth() {
        // Arrange.
        let def = r#"
source Code from "**/*.txt" {
  fact Constant match "const" name:ident "=" raw:str {
    value = raw.unquote()
  }
  fact Route match "route" path:str {
    resolved = resolve(path.unquote(), matching Code.Constant on (name), value)
  }
}
"#;
        let mut input = String::new();
        for idx in 0..18 {
            input.push_str(&format!("const c{idx} = \"{{c{}}}\"\n", idx + 1));
        }
        input.push_str("const c18 = \"end\"\nroute \"{c0}\"\n");

        // Act.
        let err = run_suite_err(def, &[("deep.txt", &input)]);

        // Assert.
        assert!(err.contains("exceeded maximum depth of 16"), "got: {err}");
    }

    #[test]
    fn evaluate_resolve_excludes_self_when_targeting_same_fact() {
        // Arrange.
        let def = r#"
source Code from "**/*.txt" {
  fact Constant match "const" name:ident "=" raw:str {
    value = raw.unquote()
    resolved = resolve(raw.unquote(), matching Code.Constant on (name), value)
  }
}
"#;

        // Act.
        let res = run_suite(def, &[("self.txt", "const a = \"{a}\"\n")]);

        // Assert.
        assert_eq!(
            res.facts["Code"][0].get("resolved"),
            Some(Value::Str("{a}".to_string()))
        );
    }

    #[test]
    fn evaluate_resolve_same_kind_duplicate_keys_excludes_only_self() {
        // Arrange.
        let def = r#"
source Code from "**/*.txt" {
  fact Constant match "const" name:ident "=" raw:str "ref" target:str {
    value = raw.unquote()
    resolved = resolve(target.unquote(), matching Code.Constant on (name), value)
  }
}
"#;

        // Act.
        let res = run_suite(
            def,
            &[
                ("b.txt", "const a = \"second\" ref \"{a}\"\n"),
                ("a.txt", "const a = \"first\" ref \"{a}\"\n"),
            ],
        );
        let by_file = |path: &str| {
            res.facts["Code"]
                .iter()
                .find(|fact| &*fact.file_path == path)
                .and_then(|fact| fact.get("resolved"))
        };

        // Assert.
        assert_eq!(
            (by_file("a.txt"), by_file("b.txt")),
            (
                Some(Value::Str("second".to_string())),
                Some(Value::Str("first".to_string())),
            )
        );
    }

    #[test]
    fn evaluate_resolve_and_format_compose_in_policy_match_derive() {
        // Arrange.
        let def = r#"
source Code from "**/*.txt" {
  fact Constant match "const" name:ident "=" raw:str {
    value = raw.unquote()
  }
  fact Route match "route" verb:ident group:ident path:str {
    resolved = resolve(path.unquote(), matching Code.Constant on (name), value)
    full = format("/{group}{resolved}")
  }
}
source Policy from "**/*.rego" {
  fact Rule match "allow" verb:ident pat:str {
    p = pat.unquote()
  }
}
derive Check.Hit from Code.Route join Policy.Rule as r on (verb) where full.matches(r.p)
"#;
        let files = [
            ("r.txt", "const seg = \"tags\"\nroute get api \"/{seg}/{{{id}}}\"\n"),
            ("p.rego", "allow get \"/api/tags/*\"\n"),
        ];

        // Act.
        let res = run_suite(def, &files);

        // Assert.
        assert_eq!(res.facts["Check"].len(), 1);
    }

    #[test]
    fn lower_source_rejects_empty_resolve_delimiter() {
        // Arrange.
        let def = r#"
source Code from "**/*.txt" {
  fact Constant match name:ident v:str
  fact Route match path:str {
    out = resolve(path, matching Code.Constant on (name), v, "", "}")
  }
}
"#;

        // Act.
        let err = compile_err(def);

        // Assert.
        assert!(err.contains("resolve requires a non-empty delimiter"), "got: {err}");
    }

    #[test]
    fn lower_source_rejects_unknown_resolve_key_field() {
        // Arrange.
        let def = r#"
source Code from "**/*.txt" {
  fact Constant match name:ident v:str
  fact Route match path:str {
    out = resolve(path, matching Code.Constant on (missing), v)
  }
}
"#;

        // Act.
        let err = compile_err(def);

        // Assert.
        assert!(err.contains("unknown join key 'missing'"), "got: {err}");
    }

    #[test]
    fn lower_source_rejects_unknown_resolve_value_field() {
        // Arrange.
        let def = r#"
source Code from "**/*.txt" {
  fact Constant match name:ident v:str
  fact Route match path:str {
    out = resolve(path, matching Code.Constant on (name), missing)
  }
}
"#;

        // Act.
        let err = compile_err(def);

        // Assert.
        assert!(err.contains("unknown field 'missing'"), "got: {err}");
    }

    #[test]
    fn lower_source_rejects_resolve_in_forbid_rule() {
        // Arrange.
        let def = r#"
source Code from "**/*.txt" {
  fact Constant match name:ident v:str
  warn BAD
    forbid path:str
    where resolve(path, matching Code.Constant on (name), v) == "x"
    message "no"
}
"#;

        // Act.
        let err = compile_err(def);

        // Assert.
        assert!(
            err.contains("cross-fact expressions cannot be used in a 'forbid' rule"),
            "got: {err}"
        );
    }

    #[test]
    fn lower_source_rejects_resolve_in_group_rule() {
        // Arrange.
        let def = r#"
source Code from "**/*.txt" {
  fact Constant match name:ident v:str
}
warn BAD
  group Code.Constant by (name)
  where resolve(name, matching Code.Constant on (name), v) == "x"
  message "no"
"#;

        // Act.
        let err = compile_err(def);

        // Assert.
        assert!(
            err.contains("cross-fact expressions cannot be used in a 'group' rule"),
            "got: {err}"
        );
    }

    #[test]
    fn lower_source_rejects_cyclic_deferred_resolve_dependency() {
        // Arrange.
        let def = r#"
source Code from "**/*.txt" {
  fact Constant match name:ident raw:str {
    value = resolve(raw, matching Code.Constant on (name), value)
  }
}
"#;

        // Act.
        let err = compile_err(def);

        // Assert.
        assert!(
            err.contains("cyclic cross-fact computed field dependency"),
            "got: {err}"
        );
    }

    #[test]
    fn evaluate_cross_plan_sum_matching_totals_across_sources_and_defaults_to_zero() {
        // Arrange.
        let def = r#"
source Pools from "**/*.pool" {
  fact Pool match "pool" name:ident {
    total = sum(matching Routing.Backend on (name == pool), weight)
  }
}
source Routing from "**/*.cfg" {
  fact Backend match "backend" pool:ident weight:int
}
"#;

        // Act.
        let out = run_suite(
            def,
            &[
                ("pools.pool", "pool api\npool empty"),
                ("backends.cfg", "backend api 60\nbackend api 40"),
            ],
        );
        let pools = &out.facts["Pools"];

        // Assert.
        assert_eq!(
            (pools[0].get("total"), pools[1].get("total")),
            (Some(Value::Int(100)), Some(Value::Int(0)))
        );
    }

    #[test]
    fn evaluate_cross_plan_sum_same_fact_excludes_current_fact() {
        // Arrange.
        let def = r#"
source Routing from "**/*.cfg" {
  fact Backend match "backend" pool:ident weight:int {
    other_weight = sum(matching Routing.Backend on (pool), weight)
  }
}
"#;

        // Act.
        let out = run_suite(def, &[("a.cfg", "backend api 30\nbackend api 70\nbackend web 50")]);
        let backends = &out.facts["Routing"];

        // Assert.
        assert_eq!(
            (
                backends[0].get("other_weight"),
                backends[1].get("other_weight"),
                backends[2].get("other_weight"),
            ),
            (Some(Value::Int(70)), Some(Value::Int(30)), Some(Value::Int(0)))
        );
    }

    #[test]
    fn evaluate_cross_plan_sum_rejects_non_integer_and_overflow() {
        // Arrange.
        let bad_def = r#"
source Pools from "**/*.pool" {
  fact Pool match "pool" name:ident {
    total = sum(matching Routing.Backend on (name == pool), weight)
  }
}
source Routing from "**/*.cfg" {
  fact Backend match "backend" pool:ident weight:ident
}
"#;
        let parsed = parse_definition_file(bad_def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();
        let derives = lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
        let cross_plan = lower_cross_fact_plan(&plans, &derives, &interner).unwrap();
        let mut sources = SourceTable::new();
        let p = sources.add("pools.pool", "pool api");
        let b = sources.add("backends.cfg", "backend api abc");
        let mut facts = BTreeMap::from([
            ("Pools".to_string(), extract_facts(&plans[0], sources.get(p)).unwrap()),
            ("Routing".to_string(), extract_facts(&plans[1], sources.get(b)).unwrap()),
        ]);

        // Act.
        let errors = evaluate_cross_plan(&cross_plan, &plans, &derives, &mut facts).unwrap_err();

        // Assert.
        assert_eq!(errors.len(), 1);
        assert!(errors[0].message.contains("must be an integer for sum"));
        assert!(errors[0].message.contains("backends.cfg@line 1"));
    }

    #[test]
    fn evaluate_cross_plan_sum_overflow_returns_eval_error() {
        // Arrange.
        let def = r#"
source Pools from "**/*.pool" {
  fact Pool match "pool" name:ident {
    total = sum(matching Routing.Backend on (name == pool), weight)
  }
}
source Routing from "**/*.cfg" {
  fact Backend match "backend" pool:ident weight:int
}
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();
        let derives = lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
        let cross_plan = lower_cross_fact_plan(&plans, &derives, &interner).unwrap();
        let mut sources = SourceTable::new();
        let p = sources.add("pools.pool", "pool api");
        let b = sources.add("backends.cfg", "backend api 9223372036854775807\nbackend api 1");
        let mut facts = BTreeMap::from([
            ("Pools".to_string(), extract_facts(&plans[0], sources.get(p)).unwrap()),
            ("Routing".to_string(), extract_facts(&plans[1], sources.get(b)).unwrap()),
        ]);

        // Act.
        let errors = evaluate_cross_plan(&cross_plan, &plans, &derives, &mut facts).unwrap_err();

        // Assert.
        assert_eq!(errors.len(), 1);
        assert!(errors[0].message.contains("integer overflow"));
    }

    #[test]
    fn lower_source_rejects_group_sum_outside_group_rule() {
        // Arrange.
        let def = r#"
source Routing from "**/*.cfg" {
  fact Backend match "backend" weight:int
  warn BAD for each b in Backend where sum(weight) > 0 message "bad"
}
"#;

        // Act.
        let err = compile_err(def);

        // Assert.
        assert!(err.contains("group 'sum(field)' can only be used in a 'group' rule"));
    }

    #[test]
    fn evaluate_cross_plan_unmatched_lookup_defaults_start_and_end_to_zero() {
        // Arrange.
        let def = r#"
source A from "**/*.a" {
  fact Item match "item" id:ident {
    other_start = lookup(matching B.Other on (id), start)
    other_end = lookup(matching B.Other on (id), end)
  }
}

source B from "**/*.b" {
  fact Other match "other" id:ident
}
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();
        let derives = lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
        let cross_plan = lower_cross_fact_plan(&plans, &derives, &interner).unwrap();
        let mut sources = SourceTable::new();
        let a = sources.add("a.a", "item one");
        let mut facts = BTreeMap::from([
            ("A".to_string(), extract_facts(&plans[0], sources.get(a)).unwrap()),
            ("B".to_string(), Vec::new()),
        ]);

        // Act.
        evaluate_cross_plan(&cross_plan, &plans, &derives, &mut facts).unwrap();

        // Assert.
        let item = &facts["A"][0];
        assert_eq!(item.get("other_start"), Some(Value::Int(0)));
        assert_eq!(item.get("other_end"), Some(Value::Int(0)));
    }

    #[test]
    fn evaluate_cross_plan_lookup_preserves_int_capture_type_and_raw_text() {
        // Arrange.
        let def = r#"
source A from "**/*.a" {
  fact Ref match "ref" id:ident {
    looked_up = lookup(matching B.Target on (id), num)
    plus_three = looked_up + 3
  }
}

source B from "**/*.b" {
  fact Target match "target" id:ident num:int
}
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();
        let derives = lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
        let cross_plan = lower_cross_fact_plan(&plans, &derives, &interner).unwrap();
        let mut sources = SourceTable::new();
        let a = sources.add("a.a", "ref x");
        let b = sources.add("b.b", "target x 007");
        let mut facts = BTreeMap::from([
            ("A".to_string(), extract_facts(&plans[0], sources.get(a)).unwrap()),
            ("B".to_string(), extract_facts(&plans[1], sources.get(b)).unwrap()),
        ]);

        // Act.
        evaluate_cross_plan(&cross_plan, &plans, &derives, &mut facts).unwrap();

        // Assert.
        let item = &facts["A"][0];
        assert_eq!(item.get("looked_up"), Some(Value::IntText("007".to_string())));
        assert_eq!(item.get("plus_three"), Some(Value::Int(10)));
    }
}
