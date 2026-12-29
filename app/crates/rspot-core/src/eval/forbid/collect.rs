// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Outer and inner pattern match collection and filter evaluation.
use std::collections::{BTreeMap, BTreeSet};

use super::EvalError;
use super::matcher::{MatchCtx, MatchState, StartFilter, build_capture_values, match_from};
use crate::{
    EvalCtx, ForbidRule, IgnoreRules, MatchedStep, RuleMatch, RuleStep, SourceFile, Span, TokenDef, TokenStream,
    lex_literals_ignoring,
};

pub(super) fn collect_matches(
    rule: &ForbidRule,
    token_defs: &[TokenDef],
    patterns: &[RuleStep],
    ignore: IgnoreRules<'_>,
    file: &SourceFile,
    stream: &TokenStream,
    errors: &mut Vec<EvalError>,
) -> Vec<RuleMatch> {
    if rule.is_excluded(file.path()) {
        return Vec::new();
    }

    let steps = &rule.steps;
    let tokens = stream.tokens();

    if steps.is_empty() || tokens.is_empty() {
        return Vec::new();
    }

    let mut matches = Vec::new();
    let start_filter = StartFilter::new(steps, token_defs, patterns);
    let match_ctx = MatchCtx {
        tokens,
        token_defs,
        patterns,
        ignore,
        source: file.text(),
    };
    let filter_env = ForbidFilterEnv {
        rule,
        patterns,
        ignore,
        file,
    };
    let mut index = 0;

    while index < tokens.len() {
        let Some(state) = try_match_rule_at(match_ctx, &start_filter, steps, index) else {
            index += 1;
            continue;
        };
        let outer_span = Span::new(tokens[index].span.start, tokens[state.tok_idx - 1].span.end);
        let end_tok = state.tok_idx;
        index = finish_outer_match(&filter_env, state, outer_span, index, end_tok, &mut matches, errors);
    }

    matches
}

fn try_match_rule_at(
    match_ctx: MatchCtx<'_>,
    start_filter: &StartFilter<'_>,
    steps: &[RuleStep],
    index: usize,
) -> Option<MatchState> {
    if !start_filter.matches(match_ctx, match_ctx.tokens[index]) {
        return None;
    }
    let state = match_from(match_ctx, index, steps)?;
    (state.tok_idx > index).then_some(state)
}

fn finish_outer_match(
    env: &ForbidFilterEnv<'_>,
    state: MatchState,
    outer_span: Span,
    start_tok: usize,
    end_tok: usize,
    matches: &mut Vec<RuleMatch>,
    errors: &mut Vec<EvalError>,
) -> usize {
    if let Some(inner) = &env.rule.inner_match {
        let inner_ctx = InnerMatchCtx {
            rule: env.rule,
            inner,
            outer_state: &state,
            outer_span,
            patterns: env.patterns,
            ignore: env.ignore,
            file: env.file,
        };
        matches.extend(collect_inner_matches(&inner_ctx, errors));
        return end_tok;
    }
    match eval_forbid_filter(env, &state.captures, &state.int_captures, outer_span, errors) {
        Some(true) => {
            matches.push(build_outer_rule_match(env.rule, state, outer_span));
            end_tok
        }
        Some(false) => start_tok + 1,
        None => end_tok,
    }
}

fn build_outer_rule_match(rule: &ForbidRule, state: MatchState, outer_span: Span) -> RuleMatch {
    RuleMatch {
        rule_id: rule.id,
        severity: rule.severity,
        span: reported_span(rule, &state.captures, outer_span),
        steps: state.matched,
        captures: state.captures,
    }
}

/// Span the diagnostic points to: the `report` capture when declared, otherwise the whole match.
pub(crate) fn reported_span(rule: &ForbidRule, captures: &BTreeMap<String, Span>, outer_span: Span) -> Span {
    rule.report
        .as_ref()
        .and_then(|name| captures.get(name).copied())
        .unwrap_or(outer_span)
}

struct InnerMatchCtx<'a> {
    rule: &'a ForbidRule,
    inner: &'a crate::InnerMatch,
    outer_state: &'a MatchState,
    outer_span: Span,
    patterns: &'a [RuleStep],
    ignore: IgnoreRules<'a>,
    file: &'a SourceFile,
}

fn collect_inner_matches(ctx: &InnerMatchCtx<'_>, errors: &mut Vec<EvalError>) -> Vec<RuleMatch> {
    let source = ctx.file.text();
    let scope_span = find_inner_scope_span(&ctx.outer_state.matched, ctx.outer_span, source);
    let inner_text = scope_span.slice(source);
    let inner_stream = lex_literals_ignoring(inner_text, &ctx.inner.tokens, ctx.ignore);
    let match_ctx = MatchCtx {
        tokens: inner_stream.tokens(),
        token_defs: &ctx.inner.tokens,
        patterns: &ctx.inner.patterns,
        ignore: ctx.ignore,
        source: inner_text,
    };
    let filter_env = ForbidFilterEnv {
        rule: ctx.rule,
        patterns: ctx.patterns,
        ignore: ctx.ignore,
        file: ctx.file,
    };
    let mut results = Vec::new();
    let mut idx = 0;

    while idx < match_ctx.tokens.len() {
        let Some(inner_state) = match_from(match_ctx, idx, &ctx.inner.steps).filter(|s| s.tok_idx > idx) else {
            idx += 1;
            continue;
        };
        let end_tok = inner_state.tok_idx;
        let (matched, next_idx) = finish_inner_match(
            &filter_env,
            ctx.outer_state,
            inner_state,
            match_ctx.tokens,
            scope_span.start,
            idx,
            end_tok,
            errors,
        );
        results.extend(matched);
        idx = next_idx;
    }

    results
}

#[allow(clippy::too_many_arguments)]
fn finish_inner_match(
    filter_env: &ForbidFilterEnv<'_>,
    outer_state: &MatchState,
    inner_state: MatchState,
    inner_tokens: &[crate::Token],
    offset: u32,
    idx: usize,
    end_tok: usize,
    errors: &mut Vec<EvalError>,
) -> (Option<RuleMatch>, usize) {
    let (merged_captures, merged_int_captures) =
        merge_inner_captures(outer_state, inner_state.captures, &inner_state.int_captures, offset);
    let match_span = Span::new(
        offset + inner_tokens[idx].span.start,
        offset + inner_tokens[end_tok - 1].span.end,
    );
    match eval_forbid_filter(filter_env, &merged_captures, &merged_int_captures, match_span, errors) {
        Some(true) => {}
        Some(false) => return (None, idx + 1),
        None => return (None, end_tok),
    }
    let shifted_steps = inner_state
        .matched
        .into_iter()
        .map(|step| shift_matched_step(step, offset))
        .collect();
    let rule_match = RuleMatch {
        rule_id: filter_env.rule.id,
        severity: filter_env.rule.severity,
        span: match_span,
        steps: shifted_steps,
        captures: merged_captures,
    };
    (Some(rule_match), end_tok)
}

fn merge_inner_captures(
    outer_state: &MatchState,
    inner_captures: BTreeMap<String, Span>,
    inner_int_captures: &BTreeSet<String>,
    offset: u32,
) -> (BTreeMap<String, Span>, BTreeSet<String>) {
    let mut merged_captures = outer_state.captures.clone();
    let mut merged_int_captures = outer_state.int_captures.clone();

    for (name, cap_span) in inner_captures {
        if inner_int_captures.contains(&name) {
            merged_int_captures.insert(name.clone());
        } else {
            merged_int_captures.remove(&name);
        }
        merged_captures.insert(name, Span::new(offset + cap_span.start, offset + cap_span.end));
    }

    (merged_captures, merged_int_captures)
}

struct ForbidFilterEnv<'a> {
    rule: &'a ForbidRule,
    patterns: &'a [RuleStep],
    ignore: IgnoreRules<'a>,
    file: &'a SourceFile,
}

fn eval_forbid_filter(
    ctx: &ForbidFilterEnv<'_>,
    captures: &BTreeMap<String, Span>,
    int_captures: &BTreeSet<String>,
    match_span: Span,
    errors: &mut Vec<EvalError>,
) -> Option<bool> {
    let Some(filter) = &ctx.rule.filter else {
        return Some(true);
    };
    let source = ctx.file.text();
    let eval_values = build_capture_values(captures, int_captures, source);
    let eval_ctx = EvalCtx {
        captures,
        values: eval_values.as_ref(),
        source,
        ignore: ctx.ignore,
        patterns: ctx.patterns,
        cross_facts: None,
    };

    match filter.try_matches_with(eval_ctx) {
        Ok(passed) => Some(passed),
        Err(message) => {
            errors.push(EvalError::for_rule(
                ctx.file.path().to_string(),
                match_span,
                ctx.rule.id,
                message,
            ));
            None
        }
    }
}

pub(crate) fn find_inner_scope_span(steps: &[MatchedStep], fallback: Span, source: &str) -> Span {
    for step in steps.iter().rev() {
        let MatchedStep::Token { span, .. } = *step else {
            continue;
        };
        if let Some(inner) = inner_delim_span(span, source) {
            return inner;
        }
    }

    fallback
}

fn inner_delim_span(span: Span, source: &str) -> Option<Span> {
    let mut chars = span.slice(source).chars();
    let (first, last) = (chars.next()?, chars.next_back()?);
    if !matches!((first, last), ('(', ')') | ('{', '}') | ('[', ']')) {
        return None;
    }
    let start = span.start + u32::try_from(first.len_utf8()).expect("delimiter fits in u32");
    let end = span.end - u32::try_from(last.len_utf8()).expect("delimiter fits in u32");
    Some(Span::new(start, end))
}

pub(crate) fn shift_matched_step(step: MatchedStep, offset: u32) -> MatchedStep {
    match step {
        MatchedStep::Token { token_id, span } => MatchedStep::Token {
            token_id,
            span: Span::new(offset + span.start, offset + span.end),
        },
        MatchedStep::Skipped { token_count, span } => MatchedStep::Skipped {
            token_count,
            span: Span::new(offset + span.start, offset + span.end),
        },
    }
}
