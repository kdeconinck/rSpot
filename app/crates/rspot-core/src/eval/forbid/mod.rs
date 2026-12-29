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
    Diagnostic, EvalCtx, FactInstance, FixAction, FixSpec, ForbidRule, IgnoreRules, ParseReport, RuleStep, SourceFile,
    SourcePlan, Span, TextEdit, TokenStream, Value,
};

use collect::{ForbidScan, collect_matches};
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
    let scan = ForbidScan {
        rule,
        token_defs: &[],
        patterns: &[],
        ignore: IgnoreRules::default(),
        file,
        stream,
    };

    let diagnostics = evaluate_forbid_with_context(scan, &mut errors);

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(diagnostics)
}

fn evaluate_forbid_with_context(scan: ForbidScan<'_>, errors: &mut Vec<EvalError>) -> Vec<Diagnostic> {
    let rule = scan.rule;
    let file = scan.file;

    collect_matches(scan, errors)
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
            fix: rule
                .fix
                .as_ref()
                .map(|spec| resolve_fix_edit(spec, matched.span, &matched.captures, file.text())),
        })
        .collect()
}

fn resolve_fix_edit(spec: &FixSpec, match_span: Span, captures: &BTreeMap<String, Span>, source: &str) -> TextEdit {
    let target_span = spec
        .target
        .as_ref()
        .and_then(|name| captures.get(name).copied())
        .unwrap_or(match_span);

    match &spec.action {
        FixAction::Replace(template) => TextEdit {
            span: target_span,
            replacement: template.render(captures, source),
        },
        FixAction::Before(template) => TextEdit {
            span: Span::new(target_span.start, target_span.start),
            replacement: template.render(captures, source),
        },
        FixAction::After(template) => TextEdit {
            span: Span::new(target_span.end, target_span.end),
            replacement: template.render(captures, source),
        },
        FixAction::Delete => TextEdit {
            span: target_span,
            replacement: String::new(),
        },
    }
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
    let has_active_rules = plan.rules.iter().any(|rule| !rule.is_excluded(file.path()));
    let has_active_fact_rules = plan
        .fact_rules
        .iter()
        .any(|rule| !rule.deferred && !rule.is_excluded(file.path()));

    let need_facts = has_active_fact_rules || include_facts;

    if !has_active_rules && !need_facts {
        return Ok(SourceEval::default());
    }

    let ignore = IgnoreRules {
        comments: &plan.comments,
        comment_exceptions: &plan.comment_exceptions,
        strings: &plan.strings,
        interpolations: &plan.interpolations,
    };

    let mut cache = StreamCache::new(plan, file, ignore);
    let mut diagnostics = Vec::new();
    let mut errors = Vec::new();

    if has_active_rules {
        let forbid_env = ActiveForbidsEnv { plan, file, ignore };

        evaluate_active_forbids(&forbid_env, &mut cache, &mut diagnostics, &mut errors);
    }

    let extracted_facts = if need_facts {
        let mut fact_eval = SourceFactEvalCtx {
            plan,
            file,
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

struct ActiveForbidsEnv<'a> {
    plan: &'a SourcePlan,
    file: &'a SourceFile,
    ignore: IgnoreRules<'a>,
}

fn evaluate_active_forbids(
    env: &ActiveForbidsEnv<'_>,
    cache: &mut StreamCache<'_>,
    diagnostics: &mut Vec<Diagnostic>,
    errors: &mut Vec<EvalError>,
) {
    for rule in env.plan.rules.iter().filter(|rule| !rule.is_excluded(env.file.path())) {
        let stream = cache.get_for_steps(&rule.steps);
        let scan = ForbidScan {
            rule,
            token_defs: &env.plan.tokens,
            patterns: &env.plan.patterns,
            ignore: env.ignore,
            file: env.file,
            stream,
        };

        diagnostics.extend(evaluate_forbid_with_context(scan, errors));
    }
}

struct SourceFactEvalCtx<'a> {
    plan: &'a SourcePlan,
    file: &'a SourceFile,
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

    for rule in ctx
        .plan
        .fact_rules
        .iter()
        .filter(|rule| !rule.deferred && !rule.is_excluded(ctx.file.path()))
    {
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

    let mut buffers = FactValueBuffers::default();

    for fact in ctx.facts.iter().filter(|fact| fact.fact_name == rule.fact_name) {
        if !matches_fact_rule(
            rule,
            fact,
            filter_keys.as_deref(),
            &mut buffers,
            &empty_caps,
            ctx,
            errors,
        ) {
            continue;
        }
        // Only populate all metadata and fields when a diagnostic is actually emitted.
        if rule.filter.is_none() || filter_keys.is_some() {
            populate_fact_values(&rule.var, fact, &mut buffers.full);
        }

        diagnostics.push(build_fact_diagnostic(rule, ctx.file.id(), fact.span, &buffers.full));
    }

    diagnostics
}

#[derive(Default)]
struct FactValueBuffers {
    filter: BTreeMap<String, Value>,
    full: BTreeMap<String, Value>,
}

fn matches_fact_rule(
    rule: &crate::FactRule,
    fact: &crate::FactInstance,
    filter_keys: Option<&[(String, String)]>,
    buffers: &mut FactValueBuffers,
    empty_caps: &BTreeMap<String, Span>,
    ctx: &FactRuleEvalCtx<'_>,
    errors: &mut Vec<EvalError>,
) -> bool {
    let Some(filter) = &rule.filter else {
        return true;
    };

    let values = select_fact_filter_values(&rule.var, fact, filter_keys, buffers);
    let check = FactFilterCheck {
        rule,
        fact,
        filter,
        values,
        empty_caps,
    };

    fact_filter_matches(check, ctx, errors)
}

fn select_fact_filter_values<'a>(
    var: &str,
    fact: &crate::FactInstance,
    filter_keys: Option<&[(String, String)]>,
    buffers: &'a mut FactValueBuffers,
) -> &'a BTreeMap<String, crate::Value> {
    let Some(keys) = filter_keys else {
        populate_fact_values(var, fact, &mut buffers.full);

        return &buffers.full;
    };

    buffers.filter.clear();

    for (prefixed, field) in keys {
        if let Some(val) = fact.get(field) {
            buffers.filter.insert(prefixed.clone(), val);
        }
    }

    &buffers.filter
}

struct FactFilterCheck<'a> {
    rule: &'a crate::FactRule,
    fact: &'a crate::FactInstance,
    filter: &'a crate::WhereExpr,
    values: &'a BTreeMap<String, Value>,
    empty_caps: &'a BTreeMap<String, Span>,
}

fn fact_filter_matches(check: FactFilterCheck<'_>, ctx: &FactRuleEvalCtx<'_>, errors: &mut Vec<EvalError>) -> bool {
    let eval_ctx = EvalCtx {
        captures: check.empty_caps,
        values: Some(check.values),
        source: ctx.file.text(),
        ignore: ctx.ignore,
        patterns: ctx.patterns,
        cross_facts: None,
    };

    check.filter.try_matches_with(eval_ctx).unwrap_or_else(|message| {
        errors.push(EvalError::for_rule(
            ctx.file.path().to_string(),
            check.fact.span,
            check.rule.id,
            message,
        ));

        false
    })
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
        fix: None,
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
        comment_exceptions: &plan.comment_exceptions,
        strings: &plan.strings,
        interpolations: &plan.interpolations,
    };

    let mut cache = StreamCache::new(plan, file, ignore);
    let mut matches = Vec::new();
    let mut errors = Vec::new();

    for rule in &plan.rules {
        let stream = cache.get_for_steps(&rule.steps);
        let scan = ForbidScan {
            rule,
            token_defs: &plan.tokens,
            patterns: &plan.patterns,
            ignore,
            file,
            stream,
        };

        matches.extend(collect_matches(scan, &mut errors));
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    matches.sort_by_key(|matched| matched.span.start);
    let stream = cache.full_stream().clone();

    Ok(ParseReport { stream, matches })
}
