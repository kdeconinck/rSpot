// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Top-level `for each` query rule evaluation.
use std::collections::{BTreeMap, BTreeSet};

use super::super::EvalError;
use super::super::cross_fact_cache::CrossFactCache;
use super::super::join::META_FIELDS;
use crate::{CrossFactCtx, Diagnostic, EvalCtx, FactInstance, IgnoreRules, QueryRule, Value, WhereExpr};

/// Evaluates top-level `for each <var> in <Source>.<Fact>` rules over extracted and derived facts.
pub fn evaluate_queries(
    query_rules: &[QueryRule],
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
) -> Result<Vec<Diagnostic>, Vec<EvalError>> {
    let mut diagnostics = Vec::new();
    let mut errors = Vec::new();
    let empty_caps = BTreeMap::new();
    let cache = CrossFactCache::new();
    let env = QueryEvalEnv {
        facts_by_source,
        cache: &cache,
        empty_caps: &empty_caps,
    };

    for rule in query_rules {
        evaluate_single_query(rule, &env, &mut diagnostics, &mut errors);
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(diagnostics)
}

struct QueryEvalEnv<'a> {
    facts_by_source: &'a BTreeMap<String, Vec<FactInstance>>,
    cache: &'a CrossFactCache,
    empty_caps: &'a BTreeMap<String, crate::Span>,
}

fn evaluate_single_query(
    rule: &QueryRule,
    env: &QueryEvalEnv<'_>,
    diagnostics: &mut Vec<Diagnostic>,
    errors: &mut Vec<EvalError>,
) {
    let Some(all_facts) = env.facts_by_source.get(&rule.source) else {
        return;
    };

    let mut facts: Vec<&FactInstance> = all_facts.iter().filter(|fact| fact.fact_name == rule.fact).collect();
    facts.sort_by(|a, b| {
        a.file_path
            .cmp(&b.file_path)
            .then_with(|| a.span.start.cmp(&b.span.start))
    });
    let filter_keys = rule
        .filter
        .as_ref()
        .and_then(|filter| query_filter_keys(&rule.var, filter));
    let mut filter_values = BTreeMap::new();
    let mut full_values = BTreeMap::new();

    for fact in facts {
        if !matches_query_fact(
            rule,
            fact,
            filter_keys.as_deref(),
            &mut filter_values,
            &mut full_values,
            env,
            errors,
        ) {
            continue;
        }
        if rule.filter.is_none() || filter_keys.is_some() {
            populate_query_values(&rule.var, fact, &mut full_values);
        }
        diagnostics.push(build_query_diagnostic(rule, fact, &full_values));
    }
}

fn matches_query_fact(
    rule: &QueryRule,
    fact: &FactInstance,
    filter_keys: Option<&[(String, String)]>,
    filter_values: &mut BTreeMap<String, Value>,
    full_values: &mut BTreeMap<String, Value>,
    env: &QueryEvalEnv<'_>,
    errors: &mut Vec<EvalError>,
) -> bool {
    let Some(filter) = &rule.filter else {
        return true;
    };
    let values = select_query_filter_values(&rule.var, fact, filter_keys, filter_values, full_values);
    query_filter_matches(
        QueryFilterCheck {
            rule,
            fact,
            filter,
            values,
        },
        env,
        errors,
    )
}

fn build_query_diagnostic(rule: &QueryRule, fact: &FactInstance, values: &BTreeMap<String, Value>) -> Diagnostic {
    Diagnostic {
        rule_id: rule.id,
        severity: rule.severity,
        location: Some(crate::DiagnosticLocation {
            source: fact.source_id,
            span: fact.span,
        }),
        message: rule.message.render_values(values),
        why: rule.why.as_ref().map(|tpl| tpl.render_values(values)),
    }
}

fn select_query_filter_values<'a>(
    var: &str,
    fact: &FactInstance,
    filter_keys: Option<&[(String, String)]>,
    filter_values: &'a mut BTreeMap<String, Value>,
    full_values: &'a mut BTreeMap<String, Value>,
) -> &'a BTreeMap<String, Value> {
    let Some(keys) = filter_keys else {
        populate_query_values(var, fact, full_values);
        return full_values;
    };

    filter_values.clear();
    for (prefixed, field) in keys {
        if let Some(val) = fact.get(field) {
            filter_values.insert(prefixed.clone(), val);
        }
    }

    filter_values
}

struct QueryFilterCheck<'a> {
    rule: &'a QueryRule,
    fact: &'a FactInstance,
    filter: &'a WhereExpr,
    values: &'a BTreeMap<String, Value>,
}

fn query_filter_matches(check: QueryFilterCheck<'_>, env: &QueryEvalEnv<'_>, errors: &mut Vec<EvalError>) -> bool {
    let ctx = EvalCtx {
        captures: env.empty_caps,
        values: Some(check.values),
        source: "",
        ignore: IgnoreRules::default(),
        patterns: &[],
        cross_facts: Some(CrossFactCtx {
            facts_by_source: env.facts_by_source,
            current_source: &check.rule.source,
            current_fact: check.fact,
            cache: env.cache,
        }),
    };

    match check.filter.try_matches_with(ctx) {
        Ok(passed) => passed,
        Err(message) => {
            errors.push(EvalError::for_rule(
                check.fact.file_path.to_string(),
                check.fact.span,
                check.rule.id,
                message,
            ));
            false
        }
    }
}

fn query_filter_keys(var: &str, filter: &WhereExpr) -> Option<Vec<(String, String)>> {
    let mut refs = BTreeSet::new();
    if !filter.collect_referenced_captures(&mut refs) {
        return None;
    }

    let prefix = format!("{var}.");
    let mut keys = Vec::with_capacity(refs.len());
    for name in refs {
        let field = name.strip_prefix(&prefix)?;
        keys.push((name.clone(), field.to_string()));
    }

    Some(keys)
}

fn populate_query_values(var: &str, fact: &FactInstance, values: &mut BTreeMap<String, Value>) {
    values.clear();

    for meta in META_FIELDS {
        if let Some(val) = fact.get(meta) {
            values.insert(format!("{var}.{meta}"), val);
        }
    }

    for (name, val) in &fact.fields {
        values.insert(format!("{var}.{name}"), val.clone());
    }
}
