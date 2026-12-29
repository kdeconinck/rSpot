// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Token-sequence `forbid` rule evaluator and source runner.

use std::collections::{BTreeMap, BTreeSet};

use super::EvalError;
use crate::{
    Diagnostic, EvalCtx, FactInstance, ForbidRule, IgnoreRules, MatchedStep, ParseReport, RuleMatch, RuleStep,
    SourceFile, SourcePlan, Span, Token, TokenDef, TokenId, TokenPattern, TokenStream, Value, lex_literals_ignoring,
};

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

    for rule in active_rules {
        let stream = cache.get_for_steps(&rule.steps);
        diagnostics.extend(evaluate_forbid_with_context(
            rule,
            &plan.tokens,
            &plan.patterns,
            ignore,
            file,
            stream,
            &mut errors,
        ));
    }

    let mut extracted_facts = Vec::new();

    if need_facts {
        let mut fact_eval = SourceFactEvalCtx {
            plan,
            file,
            active_fact_rules: &active_fact_rules,
            include_facts,
            ignore,
        };
        extracted_facts = collect_source_facts(&mut fact_eval, &mut cache, &mut diagnostics, &mut errors);
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    diagnostics.sort_by_key(|diag| diag.location.map(|loc| loc.span.start));

    Ok(SourceEval {
        diagnostics,
        facts: extracted_facts,
    })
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
        if let Some(filter) = &rule.filter {
            let values = select_fact_filter_values(
                &rule.var,
                fact,
                filter_keys.as_deref(),
                &mut filter_values,
                &mut full_values,
            );
            if !fact_filter_matches(rule, fact, filter, values, &empty_caps, ctx, errors) {
                continue;
            }
        }

        // Only populate all metadata and fields when a diagnostic is actually emitted.
        if rule.filter.is_none() || filter_keys.is_some() {
            populate_fact_values(&rule.var, fact, &mut full_values);
        }

        diagnostics.push(build_fact_diagnostic(rule, ctx.file.id(), fact.span, &full_values));
    }

    diagnostics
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

/// Lazily lexes and caches token streams for one file keyed by active isolated-token sets.
pub(crate) struct StreamCache<'a> {
    plan: &'a SourcePlan,
    file: &'a SourceFile,
    ignore: IgnoreRules<'a>,
    isolated_ids: Vec<TokenId>,
    streams: BTreeMap<Vec<TokenId>, TokenStream>,
}

impl<'a> StreamCache<'a> {
    pub(crate) fn new(plan: &'a SourcePlan, file: &'a SourceFile, ignore: IgnoreRules<'a>) -> Self {
        let isolated_ids = plan
            .tokens
            .iter()
            .filter(|def| is_isolated_token(&def.pattern))
            .map(|def| def.id)
            .collect();

        Self {
            plan,
            file,
            ignore,
            isolated_ids,
            streams: BTreeMap::new(),
        }
    }

    pub(crate) fn get_for_steps(&mut self, steps: &[RuleStep]) -> &TokenStream {
        let key = if self.isolated_ids.is_empty() {
            Vec::new()
        } else {
            let mut referenced = BTreeSet::new();
            let mut visited_patterns = BTreeSet::new();

            for step in steps {
                collect_isolated_tokens(
                    step,
                    &self.plan.tokens,
                    &self.plan.patterns,
                    &mut visited_patterns,
                    &mut referenced,
                );
            }

            referenced.into_iter().collect()
        };

        self.get_or_lex(key)
    }

    pub(crate) fn full_stream(&mut self) -> &TokenStream {
        let key = self.isolated_ids.clone();

        self.get_or_lex(key)
    }

    fn get_or_lex(&mut self, key: Vec<TokenId>) -> &TokenStream {
        let plan = self.plan;
        let file = self.file;
        let ignore = self.ignore;
        let full_count = self.isolated_ids.len();

        self.streams.entry(key.clone()).or_insert_with(|| {
            if key.len() == full_count {
                return lex_literals_ignoring(file.text(), &plan.tokens, ignore);
            }

            let filtered: Vec<TokenDef> = plan
                .tokens
                .iter()
                .filter(|def| !is_isolated_token(&def.pattern) || key.contains(&def.id))
                .cloned()
                .collect();

            lex_literals_ignoring(file.text(), &filtered, ignore)
        })
    }
}

/// Token classes that can hide or split another rule's matches when emitted globally.
fn is_isolated_token(pattern: &TokenPattern) -> bool {
    matches!(
        pattern,
        TokenPattern::Custom(_) | TokenPattern::Newline | TokenPattern::Str
    )
}

fn collect_isolated_tokens(
    step: &RuleStep,
    token_defs: &[TokenDef],
    patterns: &[RuleStep],
    visited_patterns: &mut BTreeSet<usize>,
    out: &mut BTreeSet<TokenId>,
) {
    match step {
        RuleStep::Token(id) => {
            if token_defs
                .iter()
                .any(|def| def.id == *id && is_isolated_token(&def.pattern))
            {
                out.insert(*id);
            }
        }
        RuleStep::Delim { .. } | RuleStep::Skip => {}
        RuleStep::Seq(items) | RuleStep::Alt(items) => {
            for item in items {
                collect_isolated_tokens(item, token_defs, patterns, visited_patterns, out);
            }
        }
        RuleStep::Optional(inner)
        | RuleStep::ZeroOrMore(inner)
        | RuleStep::OneOrMore(inner)
        | RuleStep::Capture { inner, .. }
        | RuleStep::Lookahead { inner, .. }
        | RuleStep::Lookbehind { inner, .. } => {
            collect_isolated_tokens(inner, token_defs, patterns, visited_patterns, out);
        }
        RuleStep::Pattern(idx) => {
            if visited_patterns.insert(*idx)
                && let Some(body) = patterns.get(*idx)
            {
                collect_isolated_tokens(body, token_defs, patterns, visited_patterns, out);
            }
        }
    }
}

fn collect_matches(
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
    let mut index = 0;

    while index < tokens.len() {
        if !start_filter.matches(match_ctx, tokens[index]) {
            index += 1;
            continue;
        }

        let Some(state) = match_from(match_ctx, index, steps) else {
            index += 1;
            continue;
        };
        if state.tok_idx <= index {
            index += 1;
            continue;
        }

        let outer_span = Span::new(tokens[index].span.start, tokens[state.tok_idx - 1].span.end);
        let end_tok = state.tok_idx;
        let filter_env = ForbidFilterEnv {
            rule,
            patterns,
            ignore,
            file,
        };
        index = finish_outer_match(&filter_env, state, outer_span, index, end_tok, &mut matches, errors);
    }

    matches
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
            matches.push(RuleMatch {
                rule_id: env.rule.id,
                severity: env.rule.severity,
                span: reported_span(env.rule, &state.captures, outer_span),
                steps: state.matched,
                captures: state.captures,
            });
            end_tok
        }
        Some(false) => start_tok + 1,
        None => end_tok,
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
    let InnerMatchCtx {
        rule,
        inner,
        outer_state,
        outer_span,
        patterns,
        ignore,
        file,
    } = *ctx;
    let source = file.text();
    let scope_span = find_inner_scope_span(&outer_state.matched, outer_span, source);
    let inner_text = scope_span.slice(source);
    let inner_stream = lex_literals_ignoring(inner_text, &inner.tokens, ignore);
    let inner_tokens = inner_stream.tokens();
    let mut results = Vec::new();
    let mut idx = 0;

    while idx < inner_tokens.len() {
        let match_ctx = MatchCtx {
            tokens: inner_tokens,
            token_defs: &inner.tokens,
            patterns: &inner.patterns,
            ignore,
            source: inner_text,
        };

        let Some(inner_state) = match_from(match_ctx, idx, &inner.steps) else {
            idx += 1;
            continue;
        };
        if inner_state.tok_idx <= idx {
            idx += 1;
            continue;
        }

        let offset = scope_span.start;
        let (merged_captures, merged_int_captures) =
            merge_inner_captures(outer_state, inner_state.captures, &inner_state.int_captures, offset);
        let match_span = Span::new(
            offset + inner_tokens[idx].span.start,
            offset + inner_tokens[inner_state.tok_idx - 1].span.end,
        );
        let filter_env = ForbidFilterEnv {
            rule,
            patterns,
            ignore,
            file,
        };
        match eval_forbid_filter(&filter_env, &merged_captures, &merged_int_captures, match_span, errors) {
            Some(true) => {}
            Some(false) => {
                idx += 1;
                continue;
            }
            None => {
                idx = inner_state.tok_idx;
                continue;
            }
        }
        let shifted_steps = inner_state
            .matched
            .into_iter()
            .map(|step| shift_matched_step(step, offset))
            .collect();

        results.push(RuleMatch {
            rule_id: rule.id,
            severity: rule.severity,
            span: match_span,
            steps: shifted_steps,
            captures: merged_captures,
        });
        idx = inner_state.tok_idx;
    }

    results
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
        if let MatchedStep::Token { span, .. } = *step {
            let text = span.slice(source);
            let mut chars = text.chars();

            if let (Some(first), Some(last)) = (chars.next(), chars.next_back())
                && matches!((first, last), ('(', ')') | ('{', '}') | ('[', ']'))
            {
                let start = span.start + u32::try_from(first.len_utf8()).expect("delimiter fits in u32");
                let end = span.end - u32::try_from(last.len_utf8()).expect("delimiter fits in u32");

                return Span::new(start, end);
            }
        }
    }

    fallback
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

#[derive(Clone, Copy)]
pub(crate) struct MatchCtx<'a> {
    pub(crate) tokens: &'a [Token],
    pub(crate) token_defs: &'a [TokenDef],
    pub(crate) patterns: &'a [RuleStep],
    pub(crate) ignore: IgnoreRules<'a>,
    pub(crate) source: &'a str,
}

#[derive(Clone)]
pub(crate) struct MatchState {
    pub(crate) tok_idx: usize,
    require_ws: bool,
    pub(crate) matched: Vec<MatchedStep>,
    pub(crate) captures: BTreeMap<String, Span>,
    pub(crate) int_captures: BTreeSet<String>,
    active_patterns: Vec<(usize, usize)>,
}

fn build_capture_values(
    captures: &BTreeMap<String, Span>,
    int_captures: &BTreeSet<String>,
    source: &str,
) -> Option<BTreeMap<String, Value>> {
    if int_captures.is_empty() {
        return None;
    }

    Some(
        captures
            .iter()
            .map(|(name, span)| {
                let raw = span.slice(source).to_string();
                let value = if int_captures.contains(name) {
                    Value::IntText(raw)
                } else {
                    Value::Str(raw)
                };
                (name.clone(), value)
            })
            .collect(),
    )
}

#[derive(Clone, Copy)]
enum Cont<'a> {
    Step(&'a RuleStep),
    Repeat { inner: &'a RuleStep, min_tok: usize },
    ExitPattern,
    ExitCapture { name: &'a str, start_tok: usize },
    EndAt(usize),
}

/// Precomputed first-token filter to skip non-matching positions without allocating matcher state.
pub(crate) enum StartFilter<'a> {
    Any,
    Tokens {
        id_mask: Option<u64>,
        ids: Vec<TokenId>,
        literal_len_mask: u64,
        literals: Vec<(TokenId, &'a str)>,
        other_ids: Vec<TokenId>,
    },
}

impl<'a> StartFilter<'a> {
    pub(crate) fn new(steps: &[RuleStep], token_defs: &'a [TokenDef], patterns: &[RuleStep]) -> Self {
        let mut ids = BTreeSet::new();
        let mut visited_patterns = BTreeSet::new();

        if collect_start_tokens(steps, patterns, &mut visited_patterns, &mut ids) || ids.is_empty() {
            return Self::Any;
        }

        let ids: Vec<TokenId> = ids.into_iter().collect();
        let id_mask = ids
            .iter()
            .all(|id| id.0 < 64)
            .then(|| ids.iter().fold(0u64, |mask, id| mask | (1u64 << id.0)));
        let mut literal_len_mask = 0u64;
        let mut literals = Vec::new();
        let mut other_ids = Vec::new();

        for &id in &ids {
            match token_defs.iter().find(|def| def.id == id).map(|def| &def.pattern) {
                Some(TokenPattern::Literal(lit)) => {
                    literal_len_mask |= 1u64 << lit.len().min(63);
                    literals.push((id, lit.as_str()));
                }
                Some(_) => other_ids.push(id),
                None => {}
            }
        }

        Self::Tokens {
            id_mask,
            ids,
            literal_len_mask,
            literals,
            other_ids,
        }
    }

    #[inline]
    pub(crate) fn matches(&self, ctx: MatchCtx<'_>, token: Token) -> bool {
        let Self::Tokens {
            id_mask,
            ids,
            literal_len_mask,
            literals,
            other_ids,
        } = self
        else {
            return true;
        };

        let id_hit = match id_mask {
            Some(mask) => token.id.0 < 64 && (mask & (1u64 << token.id.0)) != 0,
            None => ids.contains(&token.id),
        };
        if id_hit {
            return true;
        }

        let len = token.span.len();
        if (literal_len_mask & (1u64 << len.min(63))) != 0 {
            let text = token.span.slice(ctx.source);
            for &(id, lit) in literals {
                if lit.len() == len && text == lit && token_matches(ctx, token, id) {
                    return true;
                }
            }
        }

        other_ids.iter().any(|&id| token_matches(ctx, token, id))
    }
}

/// Collects token IDs that may appear first; returns `true` when `steps` can match without consuming tokens.
fn collect_start_tokens(
    steps: &[RuleStep],
    patterns: &[RuleStep],
    visited_patterns: &mut BTreeSet<usize>,
    out: &mut BTreeSet<TokenId>,
) -> bool {
    for step in steps {
        if !collect_step_start_tokens(step, patterns, visited_patterns, out) {
            return false;
        }
    }

    true
}

fn collect_step_start_tokens(
    step: &RuleStep,
    patterns: &[RuleStep],
    visited_patterns: &mut BTreeSet<usize>,
    out: &mut BTreeSet<TokenId>,
) -> bool {
    match step {
        RuleStep::Token(id) => {
            out.insert(*id);
            false
        }
        RuleStep::Delim { open, .. } => {
            out.insert(*open);
            false
        }
        RuleStep::Skip | RuleStep::Lookahead { .. } | RuleStep::Lookbehind { .. } => true,
        RuleStep::Seq(items) => collect_start_tokens(items, patterns, visited_patterns, out),
        RuleStep::Alt(branches) => {
            let mut nullable = false;
            for branch in branches {
                nullable |= collect_step_start_tokens(branch, patterns, visited_patterns, out);
            }
            nullable
        }
        RuleStep::Optional(inner) | RuleStep::ZeroOrMore(inner) => {
            collect_step_start_tokens(inner, patterns, visited_patterns, out);
            true
        }
        RuleStep::OneOrMore(inner) | RuleStep::Capture { inner, .. } => {
            collect_step_start_tokens(inner, patterns, visited_patterns, out)
        }
        RuleStep::Pattern(index) => {
            let Some(body) = patterns.get(*index) else {
                return true;
            };
            if !visited_patterns.insert(*index) {
                return true;
            }
            let nullable = collect_step_start_tokens(body, patterns, visited_patterns, out);
            visited_patterns.remove(index);
            nullable
        }
    }
}

pub(crate) fn match_from(ctx: MatchCtx<'_>, start: usize, steps: &[RuleStep]) -> Option<MatchState> {
    let cont: Vec<Cont<'_>> = steps.iter().rev().map(Cont::Step).collect();
    let state = MatchState {
        tok_idx: start,
        require_ws: false,
        matched: Vec::new(),
        captures: BTreeMap::new(),
        int_captures: BTreeSet::new(),
        active_patterns: Vec::new(),
    };

    match_cont(ctx, cont, state)
}

#[derive(Clone, Copy)]
enum ActiveUndo {
    Push,
    Pop((usize, usize)),
}

struct ChoiceFrame<'c> {
    cont: Vec<Cont<'c>>,
    tok_idx: usize,
    require_ws: bool,
    matched_len: usize,
    capture_undo_len: usize,
    active_undo_len: usize,
}

struct MatchMachine<'c> {
    state: MatchState,
    capture_undo: Vec<(&'c str, Option<Span>, bool)>,
    active_undo: Vec<ActiveUndo>,
    frames: Vec<ChoiceFrame<'c>>,
}

impl<'c> MatchMachine<'c> {
    fn new(state: MatchState) -> Self {
        Self {
            state,
            capture_undo: Vec::new(),
            active_undo: Vec::new(),
            frames: Vec::new(),
        }
    }

    fn save_fallback(&mut self, cont: Vec<Cont<'c>>) {
        self.frames.push(ChoiceFrame {
            cont,
            tok_idx: self.state.tok_idx,
            require_ws: self.state.require_ws,
            matched_len: self.state.matched.len(),
            capture_undo_len: self.capture_undo.len(),
            active_undo_len: self.active_undo.len(),
        });
    }

    fn backtrack(&mut self) -> Option<Vec<Cont<'c>>> {
        let frame = self.frames.pop()?;
        self.state.tok_idx = frame.tok_idx;
        self.state.require_ws = frame.require_ws;
        self.state.matched.truncate(frame.matched_len);

        while self.capture_undo.len() > frame.capture_undo_len {
            let (name, prev, prev_is_int) = self.capture_undo.pop().expect("undo entry exists");
            match prev {
                Some(span) => {
                    self.state.captures.insert(name.to_string(), span);
                }
                None => {
                    self.state.captures.remove(name);
                }
            }
            if prev_is_int {
                self.state.int_captures.insert(name.to_string());
            } else {
                self.state.int_captures.remove(name);
            }
        }

        while self.active_undo.len() > frame.active_undo_len {
            match self.active_undo.pop().expect("undo entry exists") {
                ActiveUndo::Push => {
                    let _ = self.state.active_patterns.pop();
                }
                ActiveUndo::Pop(entry) => {
                    self.state.active_patterns.push(entry);
                }
            }
        }

        Some(frame.cont)
    }
}

/// Returns `true` when `source[start..end]` contains only whitespace and ignored comments.
fn is_trivia_gap(source: &str, start: usize, end: usize, ignore: IgnoreRules<'_>) -> bool {
    let mut pos = start;

    while pos < end {
        let rest = &source[pos..end];

        if let Some(ch) = rest.chars().next()
            && ch.is_whitespace()
        {
            pos += ch.len_utf8();
            continue;
        }

        let longest_comment = ignore
            .comments
            .iter()
            .filter(|spec| !spec.start_marker().is_empty() && rest.starts_with(spec.start_marker()))
            .max_by_key(|spec| spec.start_marker().len());

        let Some(comment) = longest_comment else {
            return false;
        };

        let next_pos = crate::lexer::skip_comment(source, pos, comment);

        if next_pos <= pos || next_pos > end {
            return false;
        }

        pos = next_pos;
    }

    true
}

fn token_matches(ctx: MatchCtx<'_>, token: Token, expected_id: TokenId) -> bool {
    if token.id == expected_id {
        return true;
    }

    let Some(expected_def) = ctx.token_defs.iter().find(|def| def.id == expected_id) else {
        return false;
    };

    if let TokenPattern::Literal(lit) = &expected_def.pattern
        && (token.span.len() != lit.len() || token.span.slice(ctx.source) != lit)
    {
        return false;
    }

    // Allow built-in, custom, or literal patterns to match when another rule claimed the same exact span.
    crate::lexer::match_pattern_len(ctx.source, token.span.start as usize, &expected_def.pattern, ctx.ignore)
        == Some(token.span.len())
}

fn match_cont<'c>(ctx: MatchCtx<'c>, mut cont: Vec<Cont<'c>>, state: MatchState) -> Option<MatchState> {
    let patterns = ctx.patterns;
    let mut machine = MatchMachine::new(state);

    // Explicit heap stacks avoid call-stack overflows on long repetitions and sequences.
    loop {
        let Some(first) = cont.pop() else {
            return Some(machine.state);
        };

        let ok = match first {
            Cont::Step(RuleStep::Token(expected_id)) => step_token(ctx, &mut machine.state, expected_id),
            Cont::Step(RuleStep::Delim { open, close }) => step_delim(ctx, &mut machine.state, open, close),
            Cont::Step(RuleStep::Skip) => step_skip(ctx, &mut cont, &mut machine.state),
            Cont::Step(RuleStep::Seq(items)) => {
                cont.extend(items.iter().rev().map(Cont::Step));
                true
            }
            Cont::Step(RuleStep::Alt(branches)) => step_alt(&mut cont, &mut machine, branches),
            Cont::Step(RuleStep::Optional(inner)) => {
                machine.save_fallback(cont.clone());
                cont.push(Cont::Step(inner));
                true
            }
            Cont::Step(RuleStep::ZeroOrMore(inner)) => {
                machine.save_fallback(cont.clone());
                cont.push(Cont::Repeat {
                    inner,
                    min_tok: machine.state.tok_idx + 1,
                });
                cont.push(Cont::Step(inner));
                true
            }
            Cont::Step(RuleStep::OneOrMore(inner)) => {
                cont.push(Cont::Repeat {
                    inner,
                    min_tok: machine.state.tok_idx + 1,
                });
                cont.push(Cont::Step(inner));
                true
            }
            Cont::Step(RuleStep::Pattern(pattern_id)) => step_pattern(&mut cont, &mut machine, patterns, *pattern_id),
            Cont::Repeat { inner, min_tok } => step_repeat(&mut cont, &mut machine, inner, min_tok),
            Cont::Step(RuleStep::Capture { name, inner }) => {
                cont.push(Cont::ExitCapture {
                    name,
                    start_tok: machine.state.tok_idx,
                });
                cont.push(Cont::Step(inner));
                true
            }
            Cont::ExitCapture { name, start_tok } => exit_capture(ctx, &mut machine, name, start_tok),
            Cont::ExitPattern => {
                if let Some(entry) = machine.state.active_patterns.pop() {
                    machine.active_undo.push(ActiveUndo::Pop(entry));
                }
                true
            }
            Cont::EndAt(end_idx) => machine.state.tok_idx == end_idx,
            Cont::Step(RuleStep::Lookahead { negated, inner }) => {
                let probe = MatchState {
                    tok_idx: machine.state.tok_idx,
                    require_ws: machine.state.require_ws,
                    matched: Vec::new(),
                    captures: BTreeMap::new(),
                    int_captures: BTreeSet::new(),
                    active_patterns: machine.state.active_patterns.clone(),
                };
                let matched = match_cont(ctx, vec![Cont::Step(inner)], probe).is_some();

                matched != *negated
            }
            Cont::Step(RuleStep::Lookbehind { negated, inner }) => {
                let matched = matches_lookbehind(
                    ctx,
                    inner,
                    machine.state.tok_idx,
                    !machine.state.require_ws,
                    &machine.state.active_patterns,
                );

                matched != *negated
            }
        };

        if !ok {
            cont = machine.backtrack()?;
        }
    }
}

fn step_pattern<'c>(
    cont: &mut Vec<Cont<'c>>,
    machine: &mut MatchMachine<'c>,
    patterns: &'c [RuleStep],
    pattern_id: usize,
) -> bool {
    let key = (pattern_id, machine.state.tok_idx);
    // Cut unguarded left-recursive cycles at the same token position.
    if machine.state.active_patterns.contains(&key) {
        return false;
    }

    let Some(body) = patterns.get(pattern_id) else {
        return false;
    };

    machine.state.active_patterns.push(key);
    machine.active_undo.push(ActiveUndo::Push);
    cont.push(Cont::ExitPattern);
    cont.push(Cont::Step(body));

    true
}

fn step_repeat<'c>(
    cont: &mut Vec<Cont<'c>>,
    machine: &mut MatchMachine<'c>,
    inner: &'c RuleStep,
    min_tok: usize,
) -> bool {
    if machine.state.tok_idx >= min_tok {
        machine.save_fallback(cont.clone());
        cont.push(Cont::Repeat {
            inner,
            min_tok: machine.state.tok_idx + 1,
        });
        cont.push(Cont::Step(inner));
    }

    true
}

fn exit_capture<'c>(ctx: MatchCtx<'c>, machine: &mut MatchMachine<'c>, name: &'c str, start_tok: usize) -> bool {
    let span = if machine.state.tok_idx > start_tok {
        Span::new(
            ctx.tokens[start_tok].span.start,
            ctx.tokens[machine.state.tok_idx - 1].span.end,
        )
    } else {
        let offset = ctx
            .tokens
            .get(start_tok)
            .map_or(ctx.source.len() as u32, |tok| tok.span.start);
        Span::new(offset, offset)
    };
    let is_int = machine.state.tok_idx == start_tok + 1
        && matches!(
            machine.state.matched.last(),
            Some(MatchedStep::Token { token_id, .. })
                if ctx
                    .token_defs
                    .iter()
                    .any(|def| def.id == *token_id && def.pattern == crate::TokenPattern::Int)
        );
    let prev = machine.state.captures.insert(name.to_string(), span);
    let prev_is_int = if is_int {
        !machine.state.int_captures.insert(name.to_string())
    } else {
        machine.state.int_captures.remove(name)
    };
    machine.capture_undo.push((name, prev, prev_is_int));

    true
}

fn step_token(ctx: MatchCtx<'_>, state: &mut MatchState, expected_id: &TokenId) -> bool {
    let tokens = ctx.tokens;
    if state.tok_idx >= tokens.len() || !token_matches(ctx, tokens[state.tok_idx], *expected_id) {
        return false;
    }

    // Adjacent token steps may be separated only by whitespace and ignored comments.
    if state.require_ws {
        let prev_end = tokens[state.tok_idx - 1].span.end as usize;
        let next_start = tokens[state.tok_idx].span.start as usize;

        if !is_trivia_gap(ctx.source, prev_end, next_start, ctx.ignore) {
            return false;
        }
    }

    state.matched.push(MatchedStep::Token {
        token_id: *expected_id,
        span: tokens[state.tok_idx].span,
    });
    state.tok_idx += 1;
    state.require_ws = true;

    true
}

fn step_delim(ctx: MatchCtx<'_>, state: &mut MatchState, open: &TokenId, close: &TokenId) -> bool {
    let tokens = ctx.tokens;
    if state.tok_idx >= tokens.len() || tokens[state.tok_idx].id != *open {
        return false;
    }

    if state.require_ws {
        let prev_end = tokens[state.tok_idx - 1].span.end as usize;
        let next_start = tokens[state.tok_idx].span.start as usize;

        if !is_trivia_gap(ctx.source, prev_end, next_start, ctx.ignore) {
            return false;
        }
    }

    let mut depth = 1usize;
    let mut idx = state.tok_idx + 1;

    while idx < tokens.len() {
        if tokens[idx].id == *open {
            depth += 1;
        } else if tokens[idx].id == *close {
            depth -= 1;

            if depth == 0 {
                let span = Span::new(tokens[state.tok_idx].span.start, tokens[idx].span.end);
                state.matched.push(MatchedStep::Token { token_id: *open, span });
                state.tok_idx = idx + 1;
                state.require_ws = true;

                return true;
            }
        }

        idx += 1;
    }

    false
}

fn step_skip(ctx: MatchCtx<'_>, cont: &mut Vec<Cont<'_>>, state: &mut MatchState) -> bool {
    let Some(&anchor_step) = cont.last() else {
        return false;
    };
    let (anchor_id, consume_anchor) = match anchor_step {
        Cont::Step(RuleStep::Token(anchor_id)) => (*anchor_id, true),
        Cont::Step(RuleStep::Delim { open, .. }) => (*open, false),
        _ => return false,
    };
    let tokens = ctx.tokens;

    // Flatly advance to the first matching anchor without inferring delimiter nesting.
    let Some(anchor_idx) = (state.tok_idx..tokens.len()).find(|&idx| token_matches(ctx, tokens[idx], anchor_id)) else {
        return false;
    };
    let skip_start = if state.tok_idx > 0 {
        tokens[state.tok_idx - 1].span.end
    } else {
        tokens[anchor_idx].span.start
    };
    let skip_span = Span::new(skip_start, tokens[anchor_idx].span.start);

    state.matched.push(MatchedStep::Skipped {
        token_count: anchor_idx - state.tok_idx,
        span: skip_span,
    });

    if consume_anchor {
        let _ = cont.pop();
        state.matched.push(MatchedStep::Token {
            token_id: anchor_id,
            span: tokens[anchor_idx].span,
        });
        state.tok_idx = anchor_idx + 1;
        state.require_ws = true;
    } else {
        state.tok_idx = anchor_idx;
        state.require_ws = false;
    }

    true
}

fn step_alt<'c>(cont: &mut Vec<Cont<'c>>, machine: &mut MatchMachine<'c>, branches: &'c [RuleStep]) -> bool {
    let Some((first, rest_branches)) = branches.split_first() else {
        return false;
    };

    for branch in rest_branches.iter().rev() {
        let mut branch_cont = cont.clone();
        branch_cont.push(Cont::Step(branch));
        machine.save_fallback(branch_cont);
    }

    cont.push(Cont::Step(first));

    true
}

/// Checks whether `inner` matches ending immediately before token index `end_idx`.
fn matches_lookbehind(
    ctx: MatchCtx<'_>,
    inner: &RuleStep,
    end_idx: usize,
    check_gap: bool,
    active_patterns: &[(usize, usize)],
) -> bool {
    let check_boundary = check_gap && end_idx > 0 && end_idx < ctx.tokens.len();
    let boundary_is_trivia = !check_boundary
        || is_trivia_gap(
            ctx.source,
            ctx.tokens[end_idx - 1].span.end as usize,
            ctx.tokens[end_idx].span.start as usize,
            ctx.ignore,
        );

    let probe_from = |start_idx: usize| {
        if start_idx < end_idx && !boundary_is_trivia {
            return false;
        }

        let probe = MatchState {
            tok_idx: start_idx,
            require_ws: false,
            matched: Vec::new(),
            captures: BTreeMap::new(),
            int_captures: BTreeSet::new(),
            active_patterns: active_patterns.to_vec(),
        };

        match_cont(ctx, vec![Cont::EndAt(end_idx), Cont::Step(inner)], probe).is_some()
    };

    if let Some(len) = fixed_token_len(inner) {
        return end_idx >= len && probe_from(end_idx - len);
    }

    (0..=end_idx).rev().any(probe_from)
}

fn fixed_token_len(step: &RuleStep) -> Option<usize> {
    match step {
        RuleStep::Token(_) => Some(1),
        RuleStep::Lookahead { .. } | RuleStep::Lookbehind { .. } => Some(0),
        RuleStep::Seq(items) => items.iter().try_fold(0usize, |sum, item| {
            fixed_token_len(item).and_then(|len| sum.checked_add(len))
        }),
        RuleStep::Alt(branches) => {
            let mut iter = branches.iter();
            let first = fixed_token_len(iter.next()?)?;

            if iter.all(|branch| fixed_token_len(branch) == Some(first)) {
                Some(first)
            } else {
                None
            }
        }
        RuleStep::Delim { .. }
        | RuleStep::Skip
        | RuleStep::Optional(_)
        | RuleStep::ZeroOrMore(_)
        | RuleStep::OneOrMore(_)
        | RuleStep::Pattern(_)
        | RuleStep::Capture { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{evaluate_forbid, evaluate_source};
    use crate::{
        ForbidRule, Interner, LineCol, RuleStep, Severity, SourceTable, Span, Token, TokenId, TokenStream, lex_literal,
        lower_source, parse_definition,
    };

    fn make_rule(token_ids: Vec<TokenId>) -> ForbidRule {
        let mut interner = Interner::new();
        let id = interner.intern("NO_TODO");

        ForbidRule {
            id,
            severity: Severity::Warn,
            steps: token_ids.into_iter().map(RuleStep::Token).collect(),
            inner_match: None,
            captures: Vec::new(),
            filter: None,
            excludes: Vec::new(),
            report: None,
            message: crate::MessageTemplate::literal("Remove TODO."),
            why: None,
            tags: Vec::new(),
        }
    }

    fn plan_for(definition: &str) -> crate::SourcePlan {
        let ast = parse_definition(definition).unwrap();
        let mut interner = Interner::new();

        lower_source(&ast, &mut interner).unwrap()
    }

    #[test]
    fn evaluate_forbid_no_matching_tokens_returns_empty() {
        // Arrange.
        let rule = make_rule(vec![TokenId(0)]);
        let mut sources = SourceTable::new();
        let id = sources.add("a.txt", "x");
        let mut stream = TokenStream::new();
        stream.push_token(Token::new(TokenId(1), Span::new(0, 1)));

        // Act.
        let diagnostics = evaluate_forbid(&rule, sources.get(id), &stream).unwrap();

        // Assert.
        assert!(diagnostics.is_empty());
    }

    #[test]
    fn evaluate_forbid_multiple_hits_returns_all_diagnostics() {
        // Arrange.
        let rule = make_rule(vec![TokenId(0)]);
        let mut sources = SourceTable::new();
        let id = sources.add("a.txt", "TODO ok TODO");
        let stream = lex_literal("TODO ok TODO", TokenId(0), "TODO");

        // Act.
        let diagnostics = evaluate_forbid(&rule, sources.get(id), &stream).unwrap();

        // Assert.
        let spans: Vec<Span> = diagnostics.iter().map(|diag| diag.location.unwrap().span).collect();

        assert_eq!(spans, vec![Span::new(0, 4), Span::new(8, 12)]);
    }

    #[test]
    fn evaluate_forbid_invalid_where_predicate_returns_eval_error() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  warn BAD_WHERE forbid "var" name:ident where name > 5 message "bad"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("app.cs", "var x");
        let stream = crate::lex_literals("var x", &plan.tokens);

        // Act.
        let result = evaluate_forbid(&plan.rules[0], sources.get(id), &stream);

        // Assert.
        let errors = result.unwrap_err();

        assert!(errors.len() == 1 && errors[0].file_path == "app.cs");
    }

    #[test]
    fn evaluate_source_multiline_file_reports_exact_line_and_column() {
        // Arrange.
        let plan = plan_for(r#"source txt from "*.txt" { warn NO_TODO forbid "TODO" message "Remove TODO." }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("notes.txt", "line 1\n  TODO");
        let file = sources.get(id);

        // Act.
        let diagnostics = evaluate_source(&plan, file).unwrap();

        // Assert.
        let pos = file.position(diagnostics[0].location.unwrap().span.start);

        assert_eq!(pos, LineCol { line: 2, column: 3 });
    }

    #[test]
    fn evaluate_source_multiple_rules_orders_diagnostics_by_position() {
        // Arrange.
        let plan = plan_for(
            r#"
source txt from "*.txt" {
  warn NO_TODO  forbid "TODO"  message "Remove TODO."
  error NO_FIXME forbid "FIXME" message "Remove FIXME."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("notes.txt", "FIXME then TODO");
        let file = sources.get(id);

        // Act.
        let diagnostics = evaluate_source(&plan, file).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["Remove FIXME.", "Remove TODO."]);
    }

    #[test]
    fn evaluate_source_overlapping_literals_uses_longest_match() {
        // Arrange.
        let plan = plan_for(
            r#"
source txt from "*.txt" {
  warn SINGLE forbid "="  message "single"
  warn DOUBLE forbid "==" message "double"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("expr.txt", "a == b");
        let file = sources.get(id);

        // Act.
        let diagnostics = evaluate_source(&plan, file).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["double"]);
    }

    #[test]
    fn evaluate_source_exact_sequence_spans_first_to_last_token() {
        // Arrange.
        let plan = plan_for(r#"source js from "*.js" { warn NO_LOG forbid "console" "." "log" message "Avoid." }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("app.js", "console.log('hi')");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics[0].location.unwrap().span, Span::new(0, 11));
    }

    #[test]
    fn evaluate_source_sequence_with_intervening_whitespace_matches() {
        // Arrange.
        let plan = plan_for(r#"source js from "*.js" { warn NO_LOG forbid "console" "." "log" message "Avoid." }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("app.js", "console  .\n  log('hi')");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics[0].location.unwrap().span, Span::new(0, 16));
    }

    #[test]
    fn evaluate_source_sequence_with_non_whitespace_gap_does_not_match() {
        // Arrange.
        let plan = plan_for(r#"source js from "*.js" { warn NO_LOG forbid "console" "." "log" message "Avoid." }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("app.js", "console foo.log('hi')");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert!(diagnostics.is_empty());
    }

    #[test]
    fn evaluate_source_partial_sequence_does_not_match() {
        // Arrange.
        let plan = plan_for(r#"source js from "*.js" { warn NO_LOG forbid "console" "." "log" message "Avoid." }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("app.js", "console.info('hi')");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert!(diagnostics.is_empty());
    }

    #[test]
    fn evaluate_source_rule_excluding_skips_only_matching_rule() {
        // Arrange.
        let plan = plan_for(
            r#"
source txt from "**/*.txt" {
  warn NO_TODO  forbid "TODO"  excluding "**/generated/**" message "todo"
  error NO_FIXME forbid "FIXME" message "fixme"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("src/generated/notes.txt", "TODO FIXME");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["fixme"]);
    }

    #[test]
    fn evaluate_source_ignore_comments_skips_matches_inside_comments() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  ignore comments "//", "/*".."*/"
  warn NO_TODO forbid "TODO" message "Remove TODO."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("app.cs", "// TODO\n/* TODO */\nTODO");
        let file = sources.get(id);

        // Act.
        let diagnostics = evaluate_source(&plan, file).unwrap();

        // Assert.
        let pos = file.position(diagnostics[0].location.unwrap().span.start);

        assert_eq!((diagnostics.len(), pos), (1, LineCol { line: 3, column: 1 }));
    }

    #[test]
    fn evaluate_source_ignore_strings_skips_matches_inside_literals() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  ignore strings "\"", "@\"".."\""
  warn NO_TODO forbid "TODO" message "Remove TODO."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("app.cs", "var a = \"TODO\";\nvar b = @\"TODO\";\nTODO");
        let file = sources.get(id);

        // Act.
        let diagnostics = evaluate_source(&plan, file).unwrap();

        // Assert.
        let pos = file.position(diagnostics[0].location.unwrap().span.start);

        assert_eq!((diagnostics.len(), pos), (1, LineCol { line: 3, column: 1 }));
    }

    #[test]
    fn evaluate_source_ignore_strings_except_analyzes_interpolation_expr() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  ignore strings "\"" except "$\"".."{"
  warn NO_DATETIME_NOW forbid "DateTime" "." "Now" message "Use UtcNow."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("app.cs", "var a = \"DateTime.Now\";\nvar b = $\"{DateTime.Now}\";");
        let file = sources.get(id);

        // Act.
        let diagnostics = evaluate_source(&plan, file).unwrap();

        // Assert.
        let pos = file.position(diagnostics[0].location.unwrap().span.start);

        assert_eq!((diagnostics.len(), pos), (1, LineCol { line: 2, column: 12 }));
    }

    #[test]
    fn evaluate_source_flat_skip_allows_trailing_comma_and_mixed_punctuation() {
        // Arrange.
        let plan = plan_for(r#"source x from "*.x" { warn R forbid "fn" "(" ... ")" message "call" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "fn(a; b: [1, 2],)");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics[0].location.unwrap().span, Span::new(0, 17));
    }

    #[test]
    fn evaluate_source_flat_skip_stops_at_first_anchor_without_nesting() {
        // Arrange.
        let plan = plan_for(r#"source x from "*.x" { warn R forbid "(" ... ")" message "group" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "(a, (b))");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics[0].location.unwrap().span, Span::new(0, 7));
    }

    #[test]
    fn evaluate_source_flat_skip_matches_empty_span_between_anchors() {
        // Arrange.
        let plan = plan_for(r#"source x from "*.x" { warn R forbid "(" ... ")" message "group" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "call()");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics[0].location.unwrap().span, Span::new(4, 6));
    }

    #[test]
    fn evaluate_source_flat_skip_ignores_anchor_inside_string() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  ignore strings "\""
  warn R forbid "(" ... ")" message "group"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "f(\")\", x)");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics[0].location.unwrap().span, Span::new(1, 9));
    }

    #[test]
    fn evaluate_source_alternation_matches_second_branch_on_backtrack() {
        // Arrange.
        let plan = plan_for(r#"source x from "*.x" { warn R forbid ("a" | "a" "b") "c" message "m" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "a b c");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics[0].location.unwrap().span, Span::new(0, 5));
    }

    #[test]
    fn evaluate_source_optional_matches_when_present_and_absent() {
        // Arrange.
        let plan = plan_for(r#"source x from "*.x" { warn R forbid "async"? "fn" message "m" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "async fn; fn");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let spans: Vec<Span> = diagnostics.iter().map(|diag| diag.location.unwrap().span).collect();

        assert_eq!(spans, vec![Span::new(0, 8), Span::new(10, 12)]);
    }

    #[test]
    fn evaluate_source_zero_or_more_matches_repeated_dotted_segments() {
        // Arrange.
        let plan = plan_for(r#"source x from "*.x" { warn R forbid ident ("." ident)* message "m" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "a.b.c");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics[0].location.unwrap().span, Span::new(0, 5));
    }

    #[test]
    fn evaluate_source_one_or_more_backtracks_for_trailing_anchor() {
        // Arrange.
        let plan = plan_for(r#"source x from "*.x" { warn R forbid "a"+ "a" message "m" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "a a a");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics[0].location.unwrap().span, Span::new(0, 5));
    }

    #[test]
    fn evaluate_source_one_or_more_zero_progress_inner_terminates() {
        // Arrange.
        let plan = plan_for(r#"source x from "*.x" { warn R forbid ("a"?)+ "b" message "m" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "b");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics[0].location.unwrap().span, Span::new(0, 1));
    }

    #[test]
    fn evaluate_source_reused_pattern_matches_in_two_rules() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  pattern qual = ident ("." ident)*
  warn FIRST  forbid "call" qual message "first"
  error SECOND forbid "drop" qual message "second"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "call a.b; drop c.d");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["first", "second"]);
    }

    #[test]
    fn evaluate_source_recursive_balanced_pattern_matches_nested_parens() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  pattern group = "(" group* ")"
  warn R forbid group message "group"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "( ( ) ( ) )");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics[0].location.unwrap().span, Span::new(0, 11));
    }

    #[test]
    fn evaluate_source_left_recursive_pattern_terminates_safely() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  pattern a = b
  pattern b = a
  warn R forbid a message "loop"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "x");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert!(diagnostics.is_empty());
    }

    #[test]
    fn evaluate_source_for_each_rule_filters_and_interpolates_fact_fields() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  ignore comments "//"
  ignore strings "\""
  fact Route match verb:("MapGet" | "MapPost") "(" route:str ")" chain:("." ident "(" str ")")* {
    clean_route = route.unquote()
    has_tag = chain contains ".tag("
  }

  warn ROUTE_MISSING_TAG
    for each r in Route
    where !r.has_tag
    message "Route '{r.clean_route}' in '{r.file.name}' is missing a tag."
    why "Add .tag(...) to {r.verb}."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("api/Routes.cs", "MapGet(\"/ok\").tag(\"Ok\"); MapPost(\"/missing\")");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(
            (
                diagnostics.len(),
                diagnostics[0].message.as_str(),
                diagnostics[0].why.as_deref()
            ),
            (
                1,
                "Route '/missing' in 'Routes.cs' is missing a tag.",
                Some("Add .tag(...) to MapPost.")
            )
        );
    }

    #[test]
    fn evaluate_source_nested_match_reports_inner_span_line_and_column() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  ignore comments "//"
  ignore strings "\""
  warn EMPTY_REASON
    forbid "SuppressMessage" parens
    match ("reason" "=" text:str)
    where text.unquote().trim() == ""
    message "Empty reason."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.cs", "SuppressMessage(\n  \"Rule\",\n  reason = \"   \"\n)");
        let file = sources.get(id);

        // Act.
        let diagnostics = evaluate_source(&plan, file).unwrap();

        // Assert.
        let pos = file.position(diagnostics[0].location.unwrap().span.start);

        assert_eq!(
            (
                diagnostics.len(),
                pos,
                diagnostics[0].location.unwrap().span.slice(file.text())
            ),
            (1, LineCol { line: 3, column: 3 }, "reason = \"   \"")
        );
    }

    #[test]
    fn evaluate_source_nested_match_reports_multiple_inner_hits() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  ignore strings "\""
  warn EMPTY_OPTION
    forbid "options" braces
    match (key:ident "=" val:str)
    where val.unquote().trim() == ""
    message "Empty '{key}'."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "options { first = \"\"; ok = \"yes\"; second = \"   \"; }");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["Empty 'first'.", "Empty 'second'."]);
    }

    #[test]
    fn evaluate_source_does_not_contain_reports_when_subpattern_absent() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  ignore comments "//"
  ignore strings "\""
  warn R
    forbid "SuppressMessage" args:parens
    where args does not contain ("reason" "=" str)
    message "Missing reason."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.cs", r#"SuppressMessage("A", "B")"#);

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn evaluate_source_does_not_contain_ignores_when_subpattern_present() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  ignore strings "\""
  warn R
    forbid "SuppressMessage" args:parens
    where args does not contain ("reason" "=" str)
    message "Missing reason."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.cs", r#"SuppressMessage("A", reason = "Needed.")"#);

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert!(diagnostics.is_empty());
    }

    #[test]
    fn evaluate_source_contains_finds_nested_subpattern_and_ignores_comments() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  ignore comments "//"
  ignore strings "\""
  warn R
    forbid "Call" args:parens
    where args contains ("flag" "=" str)
    message "Found flag."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.cs", "Call(// flag = \"no\"\n1)\nCall(inner(flag = \"yes\"))");
        let file = sources.get(id);

        // Act.
        let diagnostics = evaluate_source(&plan, file).unwrap();

        // Assert.
        let pos = file.position(diagnostics[0].location.unwrap().span.start);

        assert_eq!((diagnostics.len(), pos), (1, LineCol { line: 3, column: 1 }));
    }

    #[test]
    fn evaluate_source_where_unquote_trim_and_lower_filter_quoted_strings() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid s:str
    where s.unquote().trim().lower() == "empty"
    message "Got '{s.unquote().trim().lower()}'."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", r#""  EmPtY  " "other" """#);

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["Got 'empty'."]);
    }

    #[test]
    fn evaluate_source_where_starts_with_and_ends_with_match_prefixes_and_suffixes() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid name:ident
    where name.startsWith("tests_") && name.endsWith("_ok")
    message "{name}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "tests_foo_ok test_foo_ok tests_foo_bad");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["tests_foo_ok"]);
    }

    #[test]
    fn evaluate_source_where_compact_removes_whitespace_inside_capture() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:(ident ("." ident)*)
    where p.compact() == "input.request.path"
    message "hit"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "input . request . path");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn evaluate_source_where_first_returns_text_before_first_separator() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:(ident ("." ident)*)
    where p.first(".") == "input"
    message "{p.first(\".\")}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "input.request.path");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["input"]);
    }

    #[test]
    fn evaluate_source_where_last_returns_text_after_last_separator() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:(ident ("." ident)*)
    where p.last(".") == "path"
    message "{p.last(\".\")}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "input.request.path");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["path"]);
    }

    #[test]
    fn evaluate_source_where_last_without_separator_returns_whole_text() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:(ident ("." ident)*)
    where p.last(".") == "input"
    message "hit"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "input");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn evaluate_source_where_parts_counts_separated_segments() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:(ident ("." ident)*)
    where p.parts(".") == 3
    message "{p.parts(\".\")}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "input.request.path");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["3"]);
    }

    #[test]
    fn evaluate_source_where_parts_without_separator_counts_one() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:(ident ("." ident)*)
    where p.parts(".") == 1
    message "hit"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "input");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn evaluate_source_where_part_returns_segment_at_index() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:(ident ("." ident)*)
    where p.part(".", 1) == "request"
    message "{p.part(\".\", 1)}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "input.request.path");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["request"]);
    }

    #[test]
    fn evaluate_source_where_part_negative_index_counts_from_end() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:(ident ("." ident)*)
    where p.part(".", -1) == "path"
    message "hit"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "input.request.path");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn evaluate_source_where_part_out_of_range_returns_empty_text() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:(ident ("." ident)*)
    where p.part(".", 5) == ""
    message "hit"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "input.request.path");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn evaluate_source_where_part_negative_index_out_of_range_returns_empty_text() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:(ident ("." ident)*)
    where p.part(".", -9) == ""
    message "hit"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "input");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn evaluate_source_where_part_with_text_index_reports_evaluation_error() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where p.part(".", "1") == "x"
    message "hit"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "input");

        // Act.
        let result = evaluate_source(&plan, sources.get(id));

        // Assert.
        assert!(result.is_err());
    }

    #[test]
    fn evaluate_source_where_first_with_empty_separator_reports_evaluation_error() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:(ident ("." ident)*)
    where p.first("") == "x"
    message "hit"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "input");

        // Act.
        let result = evaluate_source(&plan, sources.get(id));

        // Assert.
        assert!(result.is_err());
    }

    #[test]
    fn evaluate_source_where_unquote_leaves_empty_string_intact() {
        // Arrange.
        let plan = plan_for(r#"source x from "*.x" { warn R forbid s:str where s.unquote() == "" message "empty" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", r#""" "a""#);

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn evaluate_source_where_in_matches_listed_values() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where p in ("alpha", "gamma")
    message "{p}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "alpha beta gamma");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["alpha", "gamma"]);
    }

    #[test]
    fn evaluate_source_where_not_in_matches_unlisted_values() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where p not in ("alpha", "gamma")
    message "{p}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "alpha beta gamma");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["beta"]);
    }

    #[test]
    fn evaluate_source_where_in_single_item_list_matches_that_value() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where p in ("beta")
    message "{p}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "alpha beta gamma");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["beta"]);
    }

    #[test]
    fn evaluate_source_where_in_accepts_helper_result_as_value() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where p.first("_") in ("a", "c")
    message "{p}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "a_1 b_2 c_3");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["a_1", "c_3"]);
    }

    #[test]
    fn evaluate_source_where_in_compares_integers() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where p.parts("_") in (1, 3)
    message "{p}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "a b_c d_e_f");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["a", "d_e_f"]);
    }

    #[test]
    fn evaluate_source_where_in_combines_with_boolean_operators() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where p in ("a", "b") && p != "b"
    message "{p}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "a b c");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["a"]);
    }

    #[test]
    fn evaluate_source_where_negated_in_group_excludes_listed_values() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where !(p in ("a"))
    message "{p}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "a b");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["b"]);
    }

    #[test]
    fn evaluate_source_where_includes_matches_substring_anywhere() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:str
    where p.unquote().includes("api")
    message "{p}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", r#""GET /api/x" "GET /web""#);

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["\"GET /api/x\""]);
    }

    #[test]
    fn evaluate_source_where_length_counts_characters() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where p.length() > 3
    message "{p}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "ab abcd");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["abcd"]);
    }

    #[test]
    fn evaluate_source_where_length_counts_unicode_characters_not_bytes() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:str
    where p.unquote().length() == 2
    message "{p}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", r#""éé" "abc""#);

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["\"éé\""]);
    }

    #[test]
    fn evaluate_source_where_replace_substitutes_every_occurrence() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where p.replace("_", "-") == "a-b-c"
    message "{p}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "a_b_c a-b");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["a_b_c"]);
    }

    #[test]
    fn evaluate_source_where_matches_star_spans_any_characters() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:str
    where p.unquote().matches("GET /api/*")
    message "{p}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", r#""GET /api/a/b" "POST /api/a""#);

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["\"GET /api/a/b\""]);
    }

    #[test]
    fn evaluate_source_where_matches_question_mark_spans_one_character() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where p.matches("a?c")
    message "{p}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "abc ac abbc");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["abc"]);
    }

    #[test]
    fn evaluate_source_where_matches_requires_whole_text_match() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where p.matches("ab")
    message "{p}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "ab abc");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["ab"]);
    }

    #[test]
    fn evaluate_source_where_replace_with_empty_search_reports_evaluation_error() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where p.replace("", "x") == "y"
    message "hit"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "abc");

        // Act.
        let result = evaluate_source(&plan, sources.get(id));

        // Assert.
        assert!(result.is_err());
    }

    #[test]
    fn evaluate_source_for_each_where_contains_searches_fact_field() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  fact Block match "block" name:ident body:braces
  warn R
    for each b in Block
    where b.body contains ("shared" "." ident)
    message "{b.name}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "block a { shared.x } block b { other.x }");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["a"]);
    }

    #[test]
    fn evaluate_source_for_each_where_does_not_contain_searches_fact_field() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  fact Block match "block" name:ident body:braces
  warn R
    for each b in Block
    where b.body does not contain ("shared" "." ident)
    message "{b.name}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "block a { shared.x } block b { other.x }");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["b"]);
    }

    #[test]
    fn evaluate_source_report_points_diagnostic_at_named_capture() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid "app" "." verb:ident
    report verb
    message "{verb}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "app.Get");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics[0].location.unwrap().span, Span::new(4, 7));
    }

    #[test]
    fn evaluate_source_without_report_points_diagnostic_at_whole_match() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid "app" "." verb:ident
    message "{verb}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "app.Get");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics[0].location.unwrap().span, Span::new(0, 7));
    }

    #[test]
    fn evaluate_source_report_after_where_filters_before_reporting() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid "app" "." verb:ident
    where verb == "Get"
    report verb
    message "{verb}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "app.Get app.Post");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn evaluate_source_where_comparison_filters_matches() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid "port" "=" p:int
    where p > 1024 && p <= 65535
    message "High port {p}."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "port = 80; port = 8080; port = 70000");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["High port 8080."]);
    }

    #[test]
    fn evaluate_source_where_not_operator_negates_comparison() {
        // Arrange.
        let plan =
            plan_for(r#"source x from "*.x" { warn R forbid name:ident where !(name == "ok") message "{name}" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "ok bad");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["bad"]);
    }

    #[test]
    fn evaluate_source_where_and_short_circuits_invalid_rhs() {
        // Arrange.
        let plan = plan_for(r#"source x from "*.x" { warn R forbid name:ident where false && name > 5 message "m" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "abc");
        let file = sources.get(id);
        let report = super::parse_source(
            &plan_for(r#"source x from "*.x" { warn R forbid name:ident message "m" }"#),
            file,
        )
        .unwrap();

        // Act.
        let value = plan.rules[0]
            .filter
            .as_ref()
            .unwrap()
            .eval(&report.matches[0].captures, file.text());

        // Assert.
        assert_eq!(value, Ok(crate::Value::Bool(false)));
    }

    #[test]
    fn evaluate_source_where_or_short_circuits_invalid_rhs() {
        // Arrange.
        let plan = plan_for(r#"source x from "*.x" { warn R forbid name:ident where true || name > 5 message "m" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "abc");
        let file = sources.get(id);
        let report = super::parse_source(
            &plan_for(r#"source x from "*.x" { warn R forbid name:ident message "m" }"#),
            file,
        )
        .unwrap();

        // Act.
        let value = plan.rules[0]
            .filter
            .as_ref()
            .unwrap()
            .eval(&report.matches[0].captures, file.text());

        // Assert.
        assert_eq!(value, Ok(crate::Value::Bool(true)));
    }

    #[test]
    fn evaluate_source_interpolates_message_and_why_with_escapes_and_brackets() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid target:ident "(" ... ")"
    message "Avoid '{target}' [deprecated] {{literal}}."
    why "Replace '{target}'."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "alert(1)");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(
            (diagnostics[0].message.as_str(), diagnostics[0].why.as_deref()),
            ("Avoid 'alert' [deprecated] {literal}.", Some("Replace 'alert'."))
        );
    }

    #[test]
    fn parse_source_named_capture_records_matched_span() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  pattern qual = ident ("." ident)*
  warn R forbid target:qual "(" ... ")" message "m"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "console.log(1)");
        let file = sources.get(id);

        // Act.
        let report = super::parse_source(&plan, file).unwrap();

        // Assert.
        let captured = report.matches[0].captures["target"].slice(file.text());

        assert_eq!(captured, "console.log");
    }

    #[test]
    fn parse_source_alternation_capture_binds_winning_branch() {
        // Arrange.
        let plan = plan_for(r#"source x from "*.x" { warn R forbid (verb:"get" | verb:"post") message "m" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "post");
        let file = sources.get(id);

        // Act.
        let report = super::parse_source(&plan, file).unwrap();

        // Assert.
        let captured = report.matches[0].captures["verb"].slice(file.text());

        assert_eq!(captured, "post");
    }

    #[test]
    fn evaluate_source_rule_excluding_still_reports_on_non_excluded_file() {
        // Arrange.
        let plan = plan_for(
            r#"
source txt from "**/*.txt" {
  warn NO_TODO forbid "TODO" excluding "**/generated/**" message "todo"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("src/notes.txt", "TODO");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn evaluate_source_adjacent_tokens_separated_by_block_comment_matches() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  ignore comments "/*".."*/"
  warn NO_FOO forbid "foo" "(" ")" message "Avoid foo."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("app.cs", "foo /* comment */ ()");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn evaluate_source_adjacent_tokens_separated_by_line_comment_matches() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  ignore comments "//"
  warn NO_FOO forbid "foo" "(" ")" message "Avoid foo."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("app.cs", "foo // comment\n()");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn evaluate_source_adjacent_tokens_separated_by_ignored_string_does_not_match() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  ignore strings "\""
  warn NO_FOO forbid "foo" "(" ")" message "Avoid foo."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("app.cs", "foo \"text\" ()");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert!(diagnostics.is_empty());
    }

    #[test]
    fn evaluate_source_invalid_where_predicate_returns_eval_error() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  warn BAD_WHERE forbid "var" name:ident where name > 5 message "bad"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("app.cs", "var x");

        // Act.
        let result = evaluate_source(&plan, sources.get(id));

        // Assert.
        let errors = result.unwrap_err();

        assert!(errors.len() == 1 && errors[0].file_path == "app.cs");
    }

    #[test]
    fn evaluate_source_ident_matches_even_when_other_rule_uses_same_literal() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  warn CALL_RULE forbid name:ident "(" ")" message "call:{name}"
  warn FOO_RULE  forbid "foo" message "foo"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("app.cs", "foo()");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["call:foo", "foo"]);
    }

    #[test]
    fn evaluate_source_literal_parens_matches_alongside_unrelated_parens_rule() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  warn CALL_RULE  forbid name:ident "(" ")" message "call:{name}"
  warn OTHER_RULE forbid "bar" parens message "bar"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("app.cs", "foo() bar(1)");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["call:foo", "bar"]);
    }

    #[test]
    fn evaluate_source_longer_custom_token_does_not_hide_literal_rule() {
        // Arrange.
        let plan = plan_for(
            r#"
source txt from "*.txt" {
  token slug = ('a'..'z')+ '-' ('a'..'z')+
  warn FOO_RULE  forbid "foo" message "foo"
  warn SLUG_RULE forbid slug  message "slug"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.txt", "foo-bar");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["foo", "slug"]);
    }

    #[test]
    fn evaluate_source_custom_token_referenced_via_pattern_still_matches() {
        // Arrange.
        let plan = plan_for(
            r#"
source txt from "*.txt" {
  token slug = ('a'..'z')+ '-' ('a'..'z')+
  pattern slug_pat = slug
  warn FOO_RULE  forbid "foo"    message "foo"
  warn SLUG_RULE forbid slug_pat message "slug"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.txt", "foo-bar");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["foo", "slug"]);
    }

    #[test]
    fn parse_source_longer_custom_token_does_not_hide_literal_rule() {
        // Arrange.
        let plan = plan_for(
            r#"
source txt from "*.txt" {
  token slug = ('a'..'z')+ '-' ('a'..'z')+
  warn FOO_RULE  forbid "foo" message "foo"
  warn SLUG_RULE forbid slug  message "slug"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.txt", "foo-bar");

        // Act.
        let report = super::parse_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let spans: Vec<Span> = report.matches.iter().map(|matched| matched.span).collect();

        assert_eq!(spans, vec![Span::new(0, 3), Span::new(0, 7)]);
    }

    #[test]
    fn evaluate_source_newline_in_other_rule_does_not_break_multiline_match() {
        // Arrange.
        let plan = plan_for(
            r#"
source txt from "*.txt" {
  warn PAIR forbid "foo" "bar" message "pair"
  warn EOL  forbid "baz" newline message "eol"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.txt", "foo\nbar baz\n");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["pair", "eol"]);
    }

    #[test]
    fn evaluate_source_with_facts_returns_diagnostics_and_facts_together() {
        // Arrange.
        let plan = plan_for(
            r#"
source txt from "*.txt" {
  fact Item match name:ident
  warn NO_TODO forbid "TODO" message "todo"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.txt", "TODO ok");

        // Act.
        let eval = super::evaluate_source_with_facts(&plan, sources.get(id), true).unwrap();

        // Assert.
        assert_eq!((eval.diagnostics.len(), eval.facts.len()), (1, 2));
    }

    #[test]
    fn evaluate_source_count_flags_allow_body_with_more_than_two_conditions() {
        // Arrange.
        let plan = plan_for(
            r##"
source Rego from "*.rego" {
  ignore comments "#"
  ignore strings "\""
  warn TOO_MANY
    forbid "allow" "if" body:braces
    where count(body, ident ("==" | "!=") (ident | str | int)) > 2
    message "too many conditions"
}
"##,
        );
        let mut sources = SourceTable::new();
        let id = sources.add(
            "a.rego",
            "allow if { a == 1; b == 2 }\nallow if { a == 1; b == \"x\"; c != d # e == 5\n}",
        );

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn evaluate_source_count_ignores_comments_and_strings_inside_body() {
        // Arrange.
        let plan = plan_for(
            r##"
source Rego from "*.rego" {
  ignore comments "#"
  ignore strings "\""
  warn TOO_MANY
    forbid "allow" "if" body:braces
    where count(body, ident "==" int) > 2
    message "too many"
}
"##,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.rego", "allow if { a == 1; b == 2; \"c == 3\" # d == 4\n}");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert!(diagnostics.is_empty());
    }

    #[test]
    fn evaluate_source_count_with_named_pattern_in_fact_computed_field() {
        // Arrange.
        let plan = plan_for(
            r#"
source Rego from "*.rego" {
  pattern cond = ident "==" (int | str)
  fact Allow match "allow" "if" body:braces {
    conditions = count(body, cond)
  }
  warn TOO_MANY
    for each a in Allow
    where a.conditions > 2
    message "found {a.conditions}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.rego", "allow if { a == 1; b == 2; c == 3 }");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(
            diagnostics.iter().map(|d| d.message.as_str()).collect::<Vec<_>>(),
            vec!["found 3"]
        );
    }

    #[test]
    fn evaluate_source_count_for_each_field_directly_counts_matches() {
        // Arrange.
        let plan = plan_for(
            r#"
source Rego from "*.rego" {
  fact Allow match "allow" "if" body:braces
  warn TOO_MANY
    for each a in Allow
    where count(a.body, "==" ) > 1
    message "too many"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.rego", "allow if { a == 1 }\nallow if { a == 1; b == 2 }");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn evaluate_source_negative_lookahead_flags_token_unless_followed() {
        // Arrange.
        let plan = plan_for(
            r#"
source Rego from "*.rego" {
  warn ALLOW_WITHOUT_IF
    forbid "allow" not followed by "if"
    message "missing if"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.rego", "allow if { x }\nallow { y }\nallow");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
        let lines: Vec<u32> = diagnostics
            .iter()
            .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
            .collect();

        // Assert.
        assert_eq!(lines, vec![2, 3]);
    }

    #[test]
    fn evaluate_source_negative_lookahead_alternation_skips_all_branches() {
        // Arrange.
        let plan = plan_for(
            r#"
source s from "*.s" {
  warn BAD
    forbid "allow" not followed by ("if" | "else")
    message "bad"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.s", "allow if allow else allow other");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
        let spans: Vec<Span> = diagnostics.iter().map(|d| d.location.unwrap().span).collect();

        // Assert.
        assert_eq!(spans, vec![Span::new(20, 25)]);
    }

    #[test]
    fn evaluate_source_positive_lookahead_keeps_span_and_allows_overlap() {
        // Arrange.
        let plan = plan_for(
            r#"
source s from "*.s" {
  warn DOUBLE_A
    forbid "a" followed by "a"
    message "pair"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.s", "a a a");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
        let spans: Vec<Span> = diagnostics.iter().map(|d| d.location.unwrap().span).collect();

        // Assert.
        assert_eq!(spans, vec![Span::new(0, 1), Span::new(2, 3)]);
    }

    #[test]
    fn evaluate_source_negative_lookahead_respects_comments_and_unknown_gaps() {
        // Arrange.
        let plan = plan_for(
            r#"
source s from "*.s" {
  ignore comments "/*".."*/"
  warn BAD
    forbid "allow" not followed by "if"
    message "bad"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.s", "allow /* ok */ if\nallow ??? if");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
        let lines: Vec<u32> = diagnostics
            .iter()
            .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
            .collect();

        // Assert.
        assert_eq!(lines, vec![2]);
    }

    #[test]
    fn evaluate_source_negative_lookahead_sees_isolated_str_token() {
        // Arrange.
        let plan = plan_for(
            r#"
source s from "*.s" {
  warn NO_MSG
    forbid "log" not followed by str
    message "missing message"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.s", "log \"ok\"\nlog x");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
        let lines: Vec<u32> = diagnostics
            .iter()
            .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
            .collect();

        // Assert.
        assert_eq!(lines, vec![2]);
    }

    #[test]
    fn evaluate_source_negative_lookahead_in_sequence_filters_next_token() {
        // Arrange.
        let plan = plan_for(
            r#"
source s from "*.s" {
  warn BAD
    forbid "allow" not followed by "if" next:ident
    message "bad {next}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.s", "allow if x\nallow rule");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();

        // Assert.
        assert_eq!(messages, vec!["bad rule"]);
    }

    #[test]
    fn evaluate_source_negative_lookbehind_flags_unless_preceded() {
        // Arrange.
        let plan = plan_for(
            r#"
source s from "*.s" {
  warn BARE_EVAL
    forbid not preceded by "unsafe" "eval"
    message "bare eval"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.s", "eval\nunsafe eval\nsafe eval");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
        let lines: Vec<u32> = diagnostics
            .iter()
            .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
            .collect();

        // Assert.
        assert_eq!(lines, vec![1, 3]);
    }

    #[test]
    fn evaluate_source_positive_lookbehind_reports_only_target_span() {
        // Arrange.
        let plan = plan_for(
            r#"
source s from "*.s" {
  warn PUB_CLASS
    forbid preceded by "public" "class"
    message "public class"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.s", "class A\npublic class B");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
        let slices: Vec<&str> = diagnostics
            .iter()
            .map(|d| d.location.unwrap().span.slice(sources.get(id).text()))
            .collect();

        // Assert.
        assert_eq!(slices, vec!["class"]);
    }

    #[test]
    fn evaluate_source_lookbehind_multi_token_and_variable_length_match() {
        // Arrange.
        let plan = plan_for(
            r#"
source s from "*.s" {
  warn VAR_EQ
    forbid preceded by ("var" ident+) "="
    message "eq"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.s", "x = 1\nvar a b = 2");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
        let lines: Vec<u32> = diagnostics
            .iter()
            .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
            .collect();

        // Assert.
        assert_eq!(lines, vec![2]);
    }

    #[test]
    fn evaluate_source_lookbehind_respects_comments_and_unknown_gaps() {
        // Arrange.
        let plan = plan_for(
            r#"
source s from "*.s" {
  ignore comments "/*".."*/"
  warn BARE_EVAL
    forbid not preceded by "unsafe" "eval"
    message "bare eval"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.s", "unsafe /* ok */ eval\nunsafe ??? eval");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
        let lines: Vec<u32> = diagnostics
            .iter()
            .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
            .collect();

        // Assert.
        assert_eq!(lines, vec![2]);
    }

    #[test]
    fn evaluate_source_lookbehind_fixed_multi_token_sequence() {
        // Arrange.
        let plan = plan_for(
            r#"
source s from "*.s" {
  warn BAD_FN
    forbid not preceded by ("public" "static") "fn"
    message "bad fn"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.s", "public static fn a\nstatic fn b\npublic fn c");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
        let lines: Vec<u32> = diagnostics
            .iter()
            .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
            .collect();

        // Assert.
        assert_eq!(lines, vec![2, 3]);
    }

    #[test]
    fn evaluate_source_assertions_work_inside_count_and_contains() {
        // Arrange.
        let plan = plan_for(
            r#"
source s from "*.s" {
  pattern guard = "if"
  warn BAD
    forbid body:braces
    where count(body, "allow" not followed by guard) == 1
      && body contains (not preceded by "safe" "eval")
    message "bad"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add(
            "a.s",
            "{ allow if x; eval }\n{ allow { y }; safe eval }\n{ allow { y }; eval }",
        );

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
        let lines: Vec<u32> = diagnostics
            .iter()
            .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
            .collect();

        // Assert.
        assert_eq!(lines, vec![3]);
    }

    #[test]
    fn evaluate_source_quantify_all_checks_every_statement_ending() {
        // Arrange.
        let plan = plan_for(
            r#"
source s from "*.s" {
  ignore comments "//"
  ignore strings "\""
  warn MISSING_SEMI
    forbid "fn" name:ident parens body:braces
    where !all stmt in body by "\n" (stmt.endsWith(";"))
    message "missing semicolon in {name}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add(
            "a.s",
            "fn ok() {\n  let a = 1; // comment\n  return a;\n}\nfn bad() {\n  let a = 1;\n  return a\n}",
        );

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
        let lines: Vec<u32> = diagnostics
            .iter()
            .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
            .collect();

        // Assert.
        assert_eq!(lines, vec![5]);
    }

    #[test]
    fn evaluate_source_quantify_any_and_none_support_contains_on_items() {
        // Arrange.
        let plan = plan_for(
            r#"
source s from "*.s" {
  ignore comments "//"
  ignore strings "\""
  warn UNSAFE_BODY
    forbid "fn" name:ident parens body:braces
    where any stmt in body by ";" (stmt contains ("eval" "("))
      && none stmt in body by ";" (stmt == "allow_eval")
    message "unsafe {name}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add(
            "a.s",
            "fn safe() { let x = \"eval(\"; }\nfn allowed() { allow_eval; eval(x); }\nfn bad() { let a = 1; eval(a); }",
        );

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
        let lines: Vec<u32> = diagnostics
            .iter()
            .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
            .collect();

        // Assert.
        assert_eq!(lines, vec![3]);
    }

    #[test]
    fn evaluate_source_quantify_empty_group_follows_standard_vacuous_truth() {
        // Arrange.
        let plan = plan_for(
            r#"
source s from "*.s" {
  warn ALL_EMPTY
    forbid body:braces
    where all s in body by ";" (s == "x")
      && none s in body by ";" (s == "x")
      && !any s in body by ";" (s == "x")
    message "vacuous"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.s", "{ }");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn evaluate_source_quantify_supports_nesting_without_shadowing_outer_var() {
        // Arrange.
        let plan = plan_for(
            r#"
source s from "*.s" {
  warn BAD
    forbid body:braces
    where any stmt in body by ";" (
      any arg in stmt by "," (arg == "bad") && stmt.startsWith("call")
    )
    message "nested"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.s", "{ ok: a, bad; }\n{ call: a, bad; }");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
        let lines: Vec<u32> = diagnostics
            .iter()
            .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
            .collect();

        // Assert.
        assert_eq!(lines, vec![2]);
    }

    #[test]
    fn evaluate_source_item_indexes_positive_negative_and_out_of_range() {
        // Arrange.
        let plan = plan_for(
            r#"
source s from "*.s" {
  ignore strings "\""
  warn SECOND_RETURN
    forbid "fn" name:ident parens body:braces
    where item(body, ";", 1) == "return 0"
      && item(body, ";", -1).startsWith("return")
      && item(body, ";", 9) == ""
    message "second is return 0"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add(
            "a.s",
            "fn a() { foo(1, 2); return 0; }\nfn b() { return 0; foo(1, 2); }",
        );

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
        let lines: Vec<u32> = diagnostics
            .iter()
            .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
            .collect();

        // Assert.
        assert_eq!(lines, vec![1]);
    }

    #[test]
    fn evaluate_source_item_count_counts_only_top_level_items() {
        // Arrange.
        let plan = plan_for(
            r#"
source s from "*.s" {
  ignore comments "//"
  ignore strings "\""
  warn TOO_MANY_ARGS
    forbid name:ident args:parens
    where item_count(args, ",") > 2
    message "too many"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.s", "ok(f(1, 2), \"a,b\")\nbad(1, 2, 3)");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
        let lines: Vec<u32> = diagnostics
            .iter()
            .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
            .collect();

        // Assert.
        assert_eq!(lines, vec![2]);
    }

    #[test]
    fn evaluate_source_long_repetition_does_not_overflow_worker_stack() {
        // Arrange.
        let plan = plan_for(
            r#"
source json from "**/*.json" {
  preset json
  pattern value = str | "-"? int ("." int)? | ident | braces | brackets
  pattern other_setting = not followed by ("\"subscription_id\"" ":" str) str ":" value
  error MISSING_SUBSCRIPTION_ID
    forbid not preceded by ":" "{" (other_setting ",")* setting:("\"cicd\"" ":" braces) ("," other_setting)* "}"
    report setting
    message "Missing subscription_id."
}
"#,
        );
        let mut entries: Vec<String> = (0..1500).map(|idx| format!("\"k{idx}\": {idx}")).collect();
        entries.push("\"cicd\": {\"process-group\": \"default\"}".to_string());
        let text = format!("{{{}}}", entries.join(", "));
        let mut sources = SourceTable::new();
        let id = sources.add("dev.tfvars.json", text);
        let file = sources.get(id);

        // Act.
        let diagnostics = std::thread::scope(|scope| {
            scope
                .spawn(|| evaluate_source(&plan, file))
                .join()
                .expect("worker thread panicked")
        })
        .unwrap();

        // Assert.
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn evaluate_source_unclosed_generic_repetition_does_not_overflow_worker_stack() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  preset csharp
  pattern generic = "<" (ident | "." | "," | "?" | "<" | ">" | brackets | parens)* ">"
  warn LONG_GENERIC forbid generic message "generic"
}
"#,
        );
        let items: Vec<&str> = std::iter::repeat_n("a", 2000).collect();
        let text = format!("< {}", items.join(", "));
        let mut sources = SourceTable::new();
        let id = sources.add("big.cs", text);
        let file = sources.get(id);

        // Act.
        let diagnostics = std::thread::scope(|scope| {
            scope
                .spawn(|| evaluate_source(&plan, file))
                .join()
                .expect("worker thread panicked")
        })
        .unwrap();

        // Assert.
        assert!(diagnostics.is_empty());
    }

    #[test]
    fn evaluate_source_count_recursive_generic_parameters_flags_excess_count() {
        // Arrange.
        let plan = plan_for(
            r#"
source Methods from "**/*.cs" {
  preset csharp
  pattern generic = "<" (ident | "." | "," | "?" | brackets | parens | generic)* ">"
  pattern type = (ident ("." ident)* generic? | parens) ("?" | brackets)*
  pattern parameter = type ident

  warn TOO_MANY_PARAMETERS
    forbid "public" type name:ident parameters:parens
    where count(parameters, parameter) > 5
    message "'{name}' has more than 5 parameters."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add(
            "Service.cs",
            concat!(
                "public void Ok(Dictionary<string, List<int>> a, int b, int c, int d, int e) {}\n",
                "public void TooMany(",
                "Dictionary<string, List<Func<int, (string, bool?)[]>>> a, ",
                "System.Collections.Generic.IEnumerable<int?> b, ",
                "int c, string[] d, bool e, (int, int) f) {}"
            ),
        );

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(
            diagnostics.iter().map(|d| d.message.as_str()).collect::<Vec<_>>(),
            vec!["'TooMany' has more than 5 parameters."]
        );
    }

    #[test]
    fn evaluate_source_count_mutually_recursive_patterns_matches_nested_input() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  pattern a = "(" b ")" | "x"
  pattern b = "[" a "]" | a
  warn R forbid body:braces where count(body, a) == 2 message "matched"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "{ ([(x)]) x }");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn evaluate_source_contains_named_pattern_matches_in_forbid() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  pattern flat = "<" (ident | ",")* ">"
  warn R forbid all:parens where all contains (flat) message "matched"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "(A<int> x) (y)");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn evaluate_source_does_not_contain_named_pattern_skips_matching_group() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  pattern flat = "<" (ident | ",")* ">"
  warn R forbid all:parens where all does not contain (flat) message "missing"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "(A<int> x) (y)");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(
            diagnostics
                .iter()
                .map(|d| d.location.unwrap().span.slice(sources.get(id).text()))
                .collect::<Vec<_>>(),
            vec!["(y)"]
        );
    }

    #[test]
    fn evaluate_source_contains_recursive_pattern_matches_in_for_each() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  pattern generic = "<" (ident | "," | generic)* ">"
  fact Sig match name:ident args:parens
  warn R for each s in Sig where s.args contains (generic) message "{s.name}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "Hit(A<B<C<int>>> x) Miss(int y)");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(
            diagnostics.iter().map(|d| d.message.as_str()).collect::<Vec<_>>(),
            vec!["Hit"]
        );
    }

    #[test]
    fn evaluate_source_forbid_nested_match_supports_named_and_recursive_patterns() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  pattern generic = "<" (ident | "," | generic)* ">"
  pattern param = ident generic ident
  warn R forbid "fn" braces match (p:param) message "{p}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "fn { Map<string, List<int>> items; int plain }");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(
            diagnostics.iter().map(|d| d.message.as_str()).collect::<Vec<_>>(),
            vec!["Map<string, List<int>> items"]
        );
    }

    #[test]
    fn evaluate_source_count_deeply_nested_recursive_pattern_matches_all_levels() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  pattern generic = "<" (ident | "," | generic)* ">"
  warn R forbid all:parens where count(all, generic) == 2 message "ok"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "(<<<<<<<<<<int>>>>>>>>>> <a, <b, <c>>>)");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn evaluate_source_fact_rule_exposes_integer_start_and_end_metadata() {
        // Arrange.
        let def = r#"
source txt from "**/*.txt" {
  fact Tag match "tag" ":" name:ident
  info TAG
    for each t in Tag
    where t.start > 0 && t.end > t.start
    message "{t.name}:{t.start}..{t.end}"
}
"#;
        let ast = parse_definition(def).unwrap();
        let mut interner = Interner::new();
        let plan = lower_source(&ast, &mut interner).unwrap();
        let mut sources = SourceTable::new();
        let id = sources.add("a.txt", "xx tag:one");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["one:3..10"]);
    }

    #[test]
    fn evaluate_source_forbid_compares_and_calculates_int_captures_numerically() {
        // Arrange.
        let def = r#"
source txt from "**/*.txt" {
  info ORDER
    forbid "f" a:int b:int
    where a > b
    message "{a}>{b}"

  info ADD
    forbid "add" a:int b:int
    where a + b == 90 && a - b == 30 && a + 1 == 61 && a - 1 == 59
    message "{a},{b}"

  info RAW
    forbid "raw" a:int
    where a > 5
    message "{a}"
}
"#;
        let ast = parse_definition(def).unwrap();
        let mut interner = Interner::new();
        let plan = lower_source(&ast, &mut interner).unwrap();
        let mut sources = SourceTable::new();
        let id = sources.add("a.txt", "f 9 10\nf 10 9\nadd 60 30\nraw 007\n");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["10>9", "60,30", "007"]);
    }
}
