// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Detailed parse trace covering `forbid` rules (including `where` / `report` / nested `match`) and `fact` patterns.
use std::collections::BTreeMap;

use super::forbid::{MatchState, find_inner_scope_span, reported_span, shift_matched_step};
use super::{EvalError, MatchCtx, StreamCache, match_from};
use crate::{
    EvalCtx, FactDef, ForbidRule, IgnoreRules, InnerMatch, MatchedStep, Severity, SourceFile, SourcePlan, Span, Symbol,
    TokenStream, lex_literals_ignoring,
};

/// Traced pattern match produced for a `forbid` rule occurrence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TracedRuleMatch {
    /// Interned identifier of the matched rule.
    pub rule_id: Symbol,

    /// Severity configured on the matched rule.
    pub severity: Severity,

    /// Reported span (narrowed to `report <capture>` when declared, or the inner match span for nested `match`).
    pub span: Span,

    /// Full outer pattern span before `report <capture>` narrowing.
    pub outer_span: Span,

    /// Capture name used by `report <capture>`, when declared.
    pub report_capture: Option<String>,

    /// Result of evaluating the rule's `where` filter (`None` when the rule has no `where` clause).
    pub where_passed: Option<bool>,

    /// Whether this match came from a nested `match` inside balanced delimiters.
    pub is_inner: bool,

    /// Ordered segments describing each matched token and skipped span.
    pub steps: Vec<MatchedStep>,

    /// Named captures bound during the match.
    pub captures: BTreeMap<String, Span>,
}

/// Traced pattern match produced for a `fact` extractor occurrence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TracedFactMatch {
    /// Declared fact name.
    pub fact_name: String,

    /// Span covered by the matched fact (inner match span when nested `match` is declared).
    pub span: Span,

    /// Full outer pattern span before nested `match` narrowing.
    pub outer_span: Span,

    /// Whether this match came from a nested `match` inside balanced delimiters.
    pub is_inner: bool,

    /// Ordered segments describing each matched token and skipped span.
    pub steps: Vec<MatchedStep>,

    /// Named captures bound during the match.
    pub captures: BTreeMap<String, Span>,
}

/// Detailed parse trace combining token stream, `forbid` rule traces, and `fact` pattern traces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseTrace {
    /// Full token stream and unknown spans produced for the target file.
    pub stream: TokenStream,

    /// Traced `forbid` rule matches (including `where`-rejected candidates) sorted by starting offset.
    pub rules: Vec<TracedRuleMatch>,

    /// Traced `fact` pattern matches sorted by starting offset.
    pub facts: Vec<TracedFactMatch>,
}

/// Lexes `file` and produces a detailed [`ParseTrace`] covering both `forbid` rules and `fact` patterns.
pub fn parse_source_trace(plan: &SourcePlan, file: &SourceFile) -> Result<ParseTrace, Vec<EvalError>> {
    let ignore = IgnoreRules {
        comments: &plan.comments,
        comment_exceptions: &plan.comment_exceptions,
        strings: &plan.strings,
        interpolations: &plan.interpolations,
    };

    let mut cache = StreamCache::new(plan, file, ignore);
    let mut rules = Vec::new();
    let mut facts = Vec::new();
    let mut errors = Vec::new();

    let env = TraceEnv { plan, ignore, file };

    for rule in &plan.rules {
        if rule.is_excluded(file.path()) {
            continue;
        }

        let stream = cache.get_for_steps(&rule.steps);

        rules.extend(trace_forbid_rule(rule, &env, stream, &mut errors));
    }

    for def in &plan.facts {
        let stream = cache.get_for_steps(&def.steps);

        facts.extend(trace_fact_def(def, &env, stream));
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    rules.sort_by_key(|entry| (entry.outer_span.start, entry.span.start));
    facts.sort_by_key(|entry| (entry.outer_span.start, entry.span.start));
    let stream = cache.full_stream().clone();

    Ok(ParseTrace { stream, rules, facts })
}

struct TraceEnv<'a> {
    plan: &'a SourcePlan,
    ignore: IgnoreRules<'a>,
    file: &'a SourceFile,
}

struct OuterTraceMatch<'a> {
    tokens: &'a [crate::Token],
    index: usize,
    state: MatchState,
}

struct InnerMatchFrame<'a> {
    inner_tokens: &'a [crate::Token],
    offset: u32,
    start_tok: usize,
    inner_state: MatchState,
}

fn trace_forbid_rule(
    rule: &ForbidRule,
    env: &TraceEnv<'_>,
    stream: &TokenStream,
    errors: &mut Vec<EvalError>,
) -> Vec<TracedRuleMatch> {
    let tokens = stream.tokens();

    if rule.steps.is_empty() || tokens.is_empty() {
        return Vec::new();
    }

    let match_ctx = MatchCtx {
        tokens,
        token_defs: &env.plan.tokens,
        patterns: &env.plan.patterns,
        ignore: env.ignore,
        source: env.file.text(),
    };

    let mut results = Vec::new();
    let mut index = 0;

    while index < tokens.len() {
        let Some(state) = match_from(match_ctx, index, &rule.steps).filter(|s| s.tok_idx > index) else {
            index += 1;

            continue;
        };

        let outer = OuterTraceMatch { tokens, index, state };

        index = finish_traced_forbid(rule, env, outer, &mut results, errors);
    }

    results
}

fn finish_traced_forbid(
    rule: &ForbidRule,
    env: &TraceEnv<'_>,
    outer: OuterTraceMatch<'_>,
    results: &mut Vec<TracedRuleMatch>,
    errors: &mut Vec<EvalError>,
) -> usize {
    let outer_span = Span::new(
        outer.tokens[outer.index].span.start,
        outer.tokens[outer.state.tok_idx - 1].span.end,
    );

    if let Some(inner) = &rule.inner_match {
        let inner_ctx = InnerTraceCtx {
            rule,
            inner,
            outer_state: &outer.state,
            outer_span,
            env,
        };

        results.extend(trace_inner_forbid(&inner_ctx, errors));

        return outer.state.tok_idx;
    }

    let where_passed = eval_where(rule, &outer.state.captures, outer_span, env, errors);
    let span = reported_span(rule, &outer.state.captures, outer_span);
    let next = if where_passed == Some(false) {
        outer.index + 1
    } else {
        outer.state.tok_idx
    };

    results.push(TracedRuleMatch {
        rule_id: rule.id,
        severity: rule.severity,
        span,
        outer_span,
        report_capture: rule.report.clone(),
        where_passed,
        is_inner: false,
        steps: outer.state.matched,
        captures: outer.state.captures,
    });

    next
}

struct InnerTraceCtx<'a> {
    rule: &'a ForbidRule,
    inner: &'a InnerMatch,
    outer_state: &'a MatchState,
    outer_span: Span,
    env: &'a TraceEnv<'a>,
}

fn trace_inner_forbid(ctx: &InnerTraceCtx<'_>, errors: &mut Vec<EvalError>) -> Vec<TracedRuleMatch> {
    let source = ctx.env.file.text();
    let scope_span = find_inner_scope_span(&ctx.outer_state.matched, ctx.outer_span, source);
    let inner_text = scope_span.slice(source);
    let inner_stream = lex_literals_ignoring(inner_text, &ctx.inner.tokens, ctx.env.ignore);
    let match_ctx = MatchCtx {
        tokens: inner_stream.tokens(),
        token_defs: &ctx.inner.tokens,
        patterns: &ctx.inner.patterns,
        ignore: ctx.env.ignore,
        source: inner_text,
    };

    let mut results = Vec::new();
    let mut idx = 0;

    while idx < match_ctx.tokens.len() {
        let Some(inner_state) = match_from(match_ctx, idx, &ctx.inner.steps).filter(|s| s.tok_idx > idx) else {
            idx += 1;

            continue;
        };

        let frame = InnerMatchFrame {
            inner_tokens: match_ctx.tokens,
            offset: scope_span.start,
            start_tok: idx,
            inner_state,
        };

        let (traced, next_idx) = build_traced_inner_forbid(ctx, frame, errors);

        results.push(traced);
        idx = next_idx;
    }

    results
}

fn build_traced_inner_forbid(
    ctx: &InnerTraceCtx<'_>,
    frame: InnerMatchFrame<'_>,
    errors: &mut Vec<EvalError>,
) -> (TracedRuleMatch, usize) {
    let merged = merge_shifted_captures(&ctx.outer_state.captures, frame.inner_state.captures, frame.offset);
    let match_span = Span::new(
        frame.offset + frame.inner_tokens[frame.start_tok].span.start,
        frame.offset + frame.inner_tokens[frame.inner_state.tok_idx - 1].span.end,
    );

    let where_passed = eval_where(ctx.rule, &merged, match_span, ctx.env, errors);
    let shifted_steps = frame
        .inner_state
        .matched
        .into_iter()
        .map(|step| shift_matched_step(step, frame.offset))
        .collect();

    let next_idx = if where_passed == Some(false) {
        frame.start_tok + 1
    } else {
        frame.inner_state.tok_idx
    };

    let traced = TracedRuleMatch {
        rule_id: ctx.rule.id,
        severity: ctx.rule.severity,
        span: match_span,
        outer_span: ctx.outer_span,
        report_capture: None,
        where_passed,
        is_inner: true,
        steps: shifted_steps,
        captures: merged,
    };
    (traced, next_idx)
}

fn merge_shifted_captures(
    outer: &BTreeMap<String, Span>,
    inner: BTreeMap<String, Span>,
    offset: u32,
) -> BTreeMap<String, Span> {
    let mut merged = outer.clone();

    for (name, cap_span) in inner {
        merged.insert(name, Span::new(offset + cap_span.start, offset + cap_span.end));
    }

    merged
}

fn eval_where(
    rule: &ForbidRule,
    captures: &BTreeMap<String, Span>,
    span: Span,
    env: &TraceEnv<'_>,
    errors: &mut Vec<EvalError>,
) -> Option<bool> {
    let filter = rule.filter.as_ref()?;

    match filter.try_matches_with(EvalCtx {
        captures,
        values: None,
        source: env.file.text(),
        ignore: env.ignore,
        patterns: &env.plan.patterns,
        cross_facts: None,
    }) {
        Ok(passed) => Some(passed),
        Err(message) => {
            errors.push(EvalError::for_rule(env.file.path().to_string(), span, rule.id, message));

            Some(false)
        }
    }
}

fn trace_fact_def(def: &FactDef, env: &TraceEnv<'_>, stream: &TokenStream) -> Vec<TracedFactMatch> {
    let tokens = stream.tokens();

    if def.steps.is_empty() || tokens.is_empty() {
        return Vec::new();
    }

    let match_ctx = MatchCtx {
        tokens,
        token_defs: &env.plan.tokens,
        patterns: &env.plan.patterns,
        ignore: env.ignore,
        source: env.file.text(),
    };

    let mut results = Vec::new();
    let mut index = 0;

    while index < tokens.len() {
        let Some(state) = match_from(match_ctx, index, &def.steps).filter(|s| s.tok_idx > index) else {
            index += 1;

            continue;
        };

        let outer_span = Span::new(tokens[index].span.start, tokens[state.tok_idx - 1].span.end);

        index = state.tok_idx;

        if let Some(inner) = &def.inner_match {
            let ctx = InnerFactTraceCtx {
                def,
                inner,
                outer_state: &state,
                outer_span,
                env,
            };

            results.extend(trace_inner_fact(&ctx));

            continue;
        }

        results.push(TracedFactMatch {
            fact_name: def.name.clone(),
            span: outer_span,
            outer_span,
            is_inner: false,
            steps: state.matched,
            captures: state.captures,
        });
    }

    results
}

struct InnerFactTraceCtx<'a> {
    def: &'a FactDef,
    inner: &'a InnerMatch,
    outer_state: &'a MatchState,
    outer_span: Span,
    env: &'a TraceEnv<'a>,
}

fn trace_inner_fact(ctx: &InnerFactTraceCtx<'_>) -> Vec<TracedFactMatch> {
    let source = ctx.env.file.text();
    let scope_span = find_inner_scope_span(&ctx.outer_state.matched, ctx.outer_span, source);
    let inner_text = scope_span.slice(source);
    let inner_stream = lex_literals_ignoring(inner_text, &ctx.inner.tokens, ctx.env.ignore);
    let match_ctx = MatchCtx {
        tokens: inner_stream.tokens(),
        token_defs: &ctx.inner.tokens,
        patterns: &ctx.inner.patterns,
        ignore: ctx.env.ignore,
        source: inner_text,
    };

    let mut results = Vec::new();
    let mut idx = 0;

    while idx < match_ctx.tokens.len() {
        let Some(inner_state) = match_from(match_ctx, idx, &ctx.inner.steps).filter(|s| s.tok_idx > idx) else {
            idx += 1;

            continue;
        };

        let next_idx = inner_state.tok_idx;
        let frame = InnerMatchFrame {
            inner_tokens: match_ctx.tokens,
            offset: scope_span.start,
            start_tok: idx,
            inner_state,
        };

        results.push(build_traced_inner_fact(ctx, frame));
        idx = next_idx;
    }

    results
}

fn build_traced_inner_fact(ctx: &InnerFactTraceCtx<'_>, frame: InnerMatchFrame<'_>) -> TracedFactMatch {
    let merged = merge_shifted_captures(&ctx.outer_state.captures, frame.inner_state.captures, frame.offset);
    let match_span = Span::new(
        frame.offset + frame.inner_tokens[frame.start_tok].span.start,
        frame.offset + frame.inner_tokens[frame.inner_state.tok_idx - 1].span.end,
    );

    let shifted_steps = frame
        .inner_state
        .matched
        .into_iter()
        .map(|step| shift_matched_step(step, frame.offset))
        .collect();

    TracedFactMatch {
        fact_name: ctx.def.name.clone(),
        span: match_span,
        outer_span: ctx.outer_span,
        is_inner: true,
        steps: shifted_steps,
        captures: merged,
    }
}

#[cfg(test)]
mod tests {
    use super::parse_source_trace;
    use crate::{Interner, SourceTable, lower_source, parse_definition};

    #[test]
    fn parse_source_trace_records_where_results_report_capture_and_facts() {
        // Arrange.
        let def = r#"
source s from "**/*.txt" {
  fact Item match key:ident "=" val:int
  warn NO_FOO
    forbid "bad" name:ident
    where name == "foo"
    report name
    message "bad {name}"
}
"#;
        let ast = parse_definition(def).unwrap();
        let mut interner = Interner::new();
        let plan = lower_source(&ast, &mut interner).unwrap();
        let mut sources = SourceTable::new();
        let id = sources.add("a.txt", "x = 1 bad bar bad foo");

        // Act.
        let trace = parse_source_trace(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(trace.facts.len(), 1);
        assert_eq!(trace.facts[0].fact_name, "Item");
        assert_eq!(trace.rules.len(), 2);
        assert_eq!(trace.rules[0].where_passed, Some(false));
        assert_eq!(trace.rules[1].where_passed, Some(true));
        assert_eq!(trace.rules[1].report_capture.as_deref(), Some("name"));
    }
}
