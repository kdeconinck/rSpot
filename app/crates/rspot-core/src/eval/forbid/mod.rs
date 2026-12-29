// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Token-sequence `forbid` rule evaluator and source runner.
mod collect;
mod matcher;
mod stream_cache;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use super::EvalError;
use crate::{
    Diagnostic, EvalCtx, FactInstance, ForbidRule, IgnoreRules, ParseReport, RuleStep, SourceFile, SourcePlan, Span,
    TokenDef, TokenStream, Value,
};

use collect::collect_matches;
pub(crate) use collect::{find_inner_scope_span, reported_span, shift_matched_step};
pub(crate) use matcher::{MatchCtx, MatchState, StartFilter, match_from};
pub(crate) use stream_cache::StreamCache;

/// Evaluation output from a single pass over one source file.
#[derive(Debug, Default)]
pub struct SourceEval {
    /// Diagnostics emitted by active `forbid` and `for each` rules.
    pub diagnostics: Vec<Diagnostic>,

    /// Extracted facts from the same pass (populated when `include_facts` is `true`).
    pub facts: Vec<FactInstance>,
}

/// Evaluates a single [`ForbidRule`] against `stream`, returning one [`Diagnostic`] per match.
pub fn evaluate_forbid(
    rule: &ForbidRule,
    file: &SourceFile,
    stream: &TokenStream,
) -> Result<Vec<Diagnostic>, Vec<EvalError>> {
    let mut errors = Vec::new();
    let diagnostics = evaluate_forbid_with_context(rule, &[], &[], IgnoreRules::default(), file, stream, &mut errors);

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(diagnostics)
}

fn evaluate_forbid_with_context(
    rule: &ForbidRule,
    token_defs: &[TokenDef],
    patterns: &[RuleStep],
    ignore: IgnoreRules<'_>,
    file: &SourceFile,
    stream: &TokenStream,
    errors: &mut Vec<EvalError>,
) -> Vec<Diagnostic> {
    collect_matches(rule, token_defs, patterns, ignore, file, stream, errors)
        .into_iter()
        .map(|matched| Diagnostic {
            rule_id: matched.rule_id,
            severity: matched.severity,
            location: Some(crate::DiagnosticLocation {
                source: file.id(),
                span: matched.span,
            }),
            message: rule.message.render(&matched.captures, file.text()),
            why: rule.why.as_ref().map(|tpl| tpl.render(&matched.captures, file.text())),
        })
        .collect()
}

/// Evaluates all lowered rules on `file`, reusing cached token streams for a single pass per token set.
pub fn evaluate_source(plan: &SourcePlan, file: &SourceFile) -> Result<Vec<Diagnostic>, Vec<EvalError>> {
    evaluate_source_with_facts(plan, file, false).map(|eval| eval.diagnostics)
}

/// Evaluates all active rules on `file` in a single pass, optionally returning extracted facts
/// so callers running `unique` or join rules do not re-lex or re-extract.
pub fn evaluate_source_with_facts(
    plan: &SourcePlan,
    file: &SourceFile,
    include_facts: bool,
) -> Result<SourceEval, Vec<EvalError>> {
    let active_rules: Vec<&ForbidRule> = plan
        .rules
        .iter()
        .filter(|rule| !rule.is_excluded(file.path()))
        .collect();
    let active_fact_rules: Vec<&crate::FactRule> = plan
        .fact_rules
        .iter()
        .filter(|rule| !rule.deferred && !rule.is_excluded(file.path()))
        .collect();
    let need_facts = !active_fact_rules.is_empty() || include_facts;

    if active_rules.is_empty() && !need_facts {
        return Ok(SourceEval::default());
    }

    let ignore = IgnoreRules {
        comments: &plan.comments,
        strings: &plan.strings,
        interpolations: &plan.interpolations,
    };
    let mut cache = StreamCache::new(plan, file, ignore);
    let mut diagnostics = Vec::new();
    let mut errors = Vec::new();
    evaluate_active_forbids(
        &active_rules,
        plan,
        file,
        ignore,
        &mut cache,
        &mut diagnostics,
        &mut errors,
    );
    let extracted_facts = if need_facts {
        let mut fact_eval = SourceFactEvalCtx {
            plan,
            file,
            active_fact_rules: &active_fact_rules,
            include_facts,
            ignore,
        };
        collect_source_facts(&mut fact_eval, &mut cache, &mut diagnostics, &mut errors)
    } else {
        Vec::new()
    };

    if !errors.is_empty() {
        return Err(errors);
    }

    diagnostics.sort_by_key(|diag| diag.location.map(|loc| loc.span.start));

    Ok(SourceEval {
        diagnostics,
        facts: extracted_facts,
    })
}

fn evaluate_active_forbids(
    active_rules: &[&ForbidRule],
    plan: &SourcePlan,
    file: &SourceFile,
    ignore: IgnoreRules<'_>,
    cache: &mut StreamCache<'_>,
    diagnostics: &mut Vec<Diagnostic>,
    errors: &mut Vec<EvalError>,
) {
    for rule in active_rules {
        let stream = cache.get_for_steps(&rule.steps);
        diagnostics.extend(evaluate_forbid_with_context(
            rule,
            &plan.tokens,
            &plan.patterns,
            ignore,
            file,
            stream,
            errors,
        ));
    }
}

struct SourceFactEvalCtx<'a> {
    plan: &'a SourcePlan,
    file: &'a SourceFile,
    active_fact_rules: &'a [&'a crate::FactRule],
    include_facts: bool,
    ignore: IgnoreRules<'a>,
}

fn collect_source_facts(
    ctx: &mut SourceFactEvalCtx<'_>,
    cache: &mut StreamCache<'_>,
    diagnostics: &mut Vec<Diagnostic>,
    errors: &mut Vec<EvalError>,
) -> Vec<crate::FactInstance> {
    let facts = match super::facts::extract_facts_with_cache(ctx.plan, ctx.file, cache) {
        Ok(facts) => facts,
        Err(fact_errors) => {
            errors.extend(fact_errors);
            return Vec::new();
        }
    };

    let fact_ctx = FactRuleEvalCtx {
        facts: &facts,
        patterns: &ctx.plan.patterns,
        ignore: ctx.ignore,
        file: ctx.file,
    };
    for rule in ctx.active_fact_rules {
        diagnostics.extend(evaluate_fact_rule(rule, &fact_ctx, errors));
    }

    if ctx.include_facts { facts } else { Vec::new() }
}

struct FactRuleEvalCtx<'a> {
    facts: &'a [crate::FactInstance],
    patterns: &'a [RuleStep],
    ignore: IgnoreRules<'a>,
    file: &'a SourceFile,
}

fn evaluate_fact_rule(
    rule: &crate::FactRule,
    ctx: &FactRuleEvalCtx<'_>,
    errors: &mut Vec<EvalError>,
) -> Vec<Diagnostic> {
    let empty_caps = BTreeMap::new();
    let mut diagnostics = Vec::new();
    let filter_keys = rule
        .filter
        .as_ref()
        .and_then(|filter| fact_filter_keys(&rule.var, filter));
    let mut filter_values = BTreeMap::new();
    let mut full_values = BTreeMap::new();

    for fact in ctx.facts.iter().filter(|fact| fact.fact_name == rule.fact_name) {
        if !matches_fact_rule(
            rule,
            fact,
            filter_keys.as_deref(),
            &mut filter_values,
            &mut full_values,
            &empty_caps,
            ctx,
            errors,
        ) {
            continue;
        }
        // Only populate all metadata and fields when a diagnostic is actually emitted.
        if rule.filter.is_none() || filter_keys.is_some() {
            populate_fact_values(&rule.var, fact, &mut full_values);
        }
        diagnostics.push(build_fact_diagnostic(rule, ctx.file.id(), fact.span, &full_values));
    }

    diagnostics
}

#[allow(clippy::too_many_arguments)]
fn matches_fact_rule(
    rule: &crate::FactRule,
    fact: &crate::FactInstance,
    filter_keys: Option<&[(String, String)]>,
    filter_values: &mut BTreeMap<String, crate::Value>,
    full_values: &mut BTreeMap<String, crate::Value>,
    empty_caps: &BTreeMap<String, Span>,
    ctx: &FactRuleEvalCtx<'_>,
    errors: &mut Vec<EvalError>,
) -> bool {
    let Some(filter) = &rule.filter else {
        return true;
    };
    let values = select_fact_filter_values(&rule.var, fact, filter_keys, filter_values, full_values);
    fact_filter_matches(rule, fact, filter, values, empty_caps, ctx, errors)
}

fn select_fact_filter_values<'a>(
    var: &str,
    fact: &crate::FactInstance,
    filter_keys: Option<&[(String, String)]>,
    filter_values: &'a mut BTreeMap<String, crate::Value>,
    full_values: &'a mut BTreeMap<String, crate::Value>,
) -> &'a BTreeMap<String, crate::Value> {
    let Some(keys) = filter_keys else {
        populate_fact_values(var, fact, full_values);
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

fn fact_filter_matches(
    rule: &crate::FactRule,
    fact: &crate::FactInstance,
    filter: &crate::WhereExpr,
    values: &BTreeMap<String, crate::Value>,
    empty_caps: &BTreeMap<String, Span>,
    ctx: &FactRuleEvalCtx<'_>,
    errors: &mut Vec<EvalError>,
) -> bool {
    let eval_ctx = EvalCtx {
        captures: empty_caps,
        values: Some(values),
        source: ctx.file.text(),
        ignore: ctx.ignore,
        patterns: ctx.patterns,
        cross_facts: None,
    };

    match filter.try_matches_with(eval_ctx) {
        Ok(passed) => passed,
        Err(message) => {
            errors.push(EvalError::for_rule(
                ctx.file.path().to_string(),
                fact.span,
                rule.id,
                message,
            ));
            false
        }
    }
}

fn build_fact_diagnostic(
    rule: &crate::FactRule,
    source: crate::SourceId,
    span: Span,
    values: &BTreeMap<String, crate::Value>,
) -> Diagnostic {
    Diagnostic {
        rule_id: rule.id,
        severity: rule.severity,
        location: Some(crate::DiagnosticLocation { source, span }),
        message: rule.message.render_values(values),
        why: rule.why.as_ref().map(|tpl| tpl.render_values(values)),
    }
}

fn fact_filter_keys(var: &str, filter: &crate::WhereExpr) -> Option<Vec<(String, String)>> {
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

fn populate_fact_values(var: &str, fact: &crate::FactInstance, values: &mut BTreeMap<String, Value>) {
    values.clear();

    for meta in [
        "file.path",
        "file.dir",
        "file.name",
        "file.ext",
        "line",
        "start",
        "end",
        "span",
    ] {
        if let Some(val) = fact.get(meta) {
            values.insert(format!("{var}.{meta}"), val);
        }
    }

    for (name, val) in &fact.fields {
        values.insert(format!("{var}.{name}"), val.clone());
    }
}

/// Lexes and evaluates `file`, returning the token stream and detailed rule match trees.
pub fn parse_source(plan: &SourcePlan, file: &SourceFile) -> Result<ParseReport, Vec<EvalError>> {
    let ignore = IgnoreRules {
        comments: &plan.comments,
        strings: &plan.strings,
        interpolations: &plan.interpolations,
    };
    let mut cache = StreamCache::new(plan, file, ignore);
    let mut matches = Vec::new();
    let mut errors = Vec::new();

    for rule in &plan.rules {
        let stream = cache.get_for_steps(&rule.steps);
        matches.extend(collect_matches(
            rule,
            &plan.tokens,
            &plan.patterns,
            ignore,
            file,
            stream,
            &mut errors,
        ));
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    matches.sort_by_key(|matched| matched.span.start);
    let stream = cache.full_stream().clone();

    Ok(ParseReport { stream, matches })
}
