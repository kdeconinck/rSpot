// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Cross-fact expression evaluators (`exists`, `sum`, `count`, `lookup`, `resolve`).
mod plan_eval;
#[cfg(test)]
mod tests;

use std::cmp::Reverse;
use std::collections::BTreeMap;

use super::cross_fact_cache::{ResolveIndex, is_same_fact, value_to_key};
use crate::{CrossFactQuery, EvalCtx, FactInstance, JoinRelation, ResolveQuery, Value};

pub use plan_eval::{evaluate_cross_plan, evaluate_cross_plan_with_liveness, evaluate_deferred_fact_rules};

/// Maximum recursion depth allowed while expanding nested holes in `resolve(...)`.
const MAX_RESOLVE_DEPTH: usize = 16;

/// Evaluates `exists <relation> Source.Fact [on (...)]` as a boolean value.
pub(crate) fn eval_cross_fact_exists(query: &CrossFactQuery, ctx: &EvalCtx<'_>) -> Result<Value, String> {
    let found = query_matches(query, ctx, |target_all, bucket, relation, current, same_kind| {
        bucket
            .iter()
            .any(|&idx| candidate_matches(relation, current, &target_all[idx], same_kind))
    })?;

    Ok(Value::Bool(found.unwrap_or(false)))
}

fn candidate_matches(relation: JoinRelation, current: &FactInstance, cand: &FactInstance, same_kind: bool) -> bool {
    if relation == JoinRelation::Matching {
        return !(same_kind && is_same_fact(current, cand));
    }
    !(same_kind && cand.span == current.span) && positional_matches(relation, current, cand)
}

/// Parses a value as a strict signed decimal integer (matching both `Value::Int` and `int` capture strings).
pub(crate) fn parse_strict_int(value: &Value, field: &str) -> Result<i64, String> {
    match value {
        Value::Int(num) => Ok(*num),
        Value::Str(text) | Value::IntText(text) => parse_strict_int_text(text, field),
        Value::Bool(flag) => Err(format!("field '{field}' must be an integer for sum, got '{flag}'")),
    }
}

fn parse_strict_int_text(text: &str, field: &str) -> Result<i64, String> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!("field '{field}' must be an integer for sum, got '{text}'"));
    }
    text.parse::<i64>()
        .map_err(|_| format!("integer overflow parsing field '{field}' ('{text}')"))
}

/// Evaluates `sum(<relation> Source.Fact [on (...)], field)` as a checked integer total.
///
/// Excludes self when both sides refer to the same `Source.Fact` (matching `count` and `lookup`).
pub(crate) fn eval_cross_fact_sum(query: &CrossFactQuery, field: &str, ctx: &EvalCtx<'_>) -> Result<Value, String> {
    let total = query_matches(query, ctx, |target_all, bucket, relation, current, same_kind| {
        sum_matching_bucket(query, field, target_all, bucket, relation, current, same_kind)
    })?;

    match total {
        Some(res) => res.map(Value::Int),
        None => Ok(Value::Int(0)),
    }
}

fn sum_matching_bucket(
    query: &CrossFactQuery,
    field: &str,
    target_all: &[FactInstance],
    bucket: &[usize],
    relation: JoinRelation,
    current: &FactInstance,
    same_kind: bool,
) -> Result<i64, String> {
    let mut acc: i64 = 0;
    for &idx in bucket {
        let cand = &target_all[idx];
        if !candidate_matches(relation, current, cand, same_kind) {
            continue;
        }
        let val = cand.get(field).ok_or_else(|| {
            format!(
                "missing field '{field}' on '{}.{}' ({}@line {})",
                query.source, query.fact, cand.file_path, cand.line
            )
        })?;
        let num =
            parse_strict_int(&val, field).map_err(|msg| format!("{msg} ({}@line {})", cand.file_path, cand.line))?;
        acc = acc.checked_add(num).ok_or_else(|| {
            format!(
                "integer overflow summing '{field}' on '{}.{}' ({}@line {})",
                query.source, query.fact, cand.file_path, cand.line
            )
        })?;
    }
    Ok(acc)
}

/// Evaluates `count(<relation> Source.Fact [on (...)])` as an integer value.
pub(crate) fn eval_cross_fact_count(query: &CrossFactQuery, ctx: &EvalCtx<'_>) -> Result<Value, String> {
    let total = query_matches(query, ctx, |target_all, bucket, relation, current, same_kind| {
        bucket
            .iter()
            .filter(|&&idx| candidate_matches(relation, current, &target_all[idx], same_kind))
            .count()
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
            cursor += append_resolve_hole(after_open, query, lookup, depth, active, &mut output)?;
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

fn append_resolve_hole<'a>(
    after_open: &str,
    query: &ResolveQuery,
    lookup: &impl Fn(&str) -> Option<&'a str>,
    depth: usize,
    active: &mut Vec<String>,
    output: &mut String,
) -> Result<usize, String> {
    let open = query.open.as_str();
    let close = query.close.as_str();
    let Some(end_rel) = after_open.find(close) else {
        output.push_str(open);
        output.push_str(after_open);
        return Ok(open.len() + after_open.len());
    };
    let raw_hole = &after_open[..end_rel];
    match expand_resolve_hole(raw_hole, query, lookup, depth, active)? {
        Some(expanded) => output.push_str(&expanded),
        None => {
            output.push_str(open);
            output.push_str(raw_hole);
            output.push_str(close);
        }
    }
    Ok(open.len() + end_rel + close.len())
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
