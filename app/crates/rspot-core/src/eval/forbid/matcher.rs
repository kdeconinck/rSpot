// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Backtracking token-sequence pattern matcher and start-token filter.
use std::collections::{BTreeMap, BTreeSet};

use crate::{IgnoreRules, MatchedStep, RuleStep, Span, Token, TokenDef, TokenId, TokenPattern, Value};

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

pub(super) fn build_capture_values(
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

        let (literal_len_mask, literals, other_ids) = partition_start_tokens(&ids, token_defs);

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

        if (literal_len_mask & (1u64 << len.min(63))) != 0 && literal_start_matches(ctx, token, literals) {
            return true;
        }

        other_ids.iter().any(|&id| token_matches(ctx, token, id))
    }
}

fn partition_start_tokens<'a>(
    ids: &[TokenId],
    token_defs: &'a [TokenDef],
) -> (u64, Vec<(TokenId, &'a str)>, Vec<TokenId>) {
    let mut literal_len_mask = 0u64;
    let mut literals = Vec::new();
    let mut other_ids = Vec::new();

    for &id in ids {
        let Some(def) = token_defs.iter().find(|def| def.id == id) else {
            continue;
        };

        if let TokenPattern::Literal(lit) = &def.pattern {
            literal_len_mask |= 1u64 << lit.len().min(63);
            literals.push((id, lit.as_str()));
        } else {
            other_ids.push(id);
        }
    }
    (literal_len_mask, literals, other_ids)
}

fn literal_start_matches(ctx: MatchCtx<'_>, token: Token, literals: &[(TokenId, &str)]) -> bool {
    let len = token.span.len();
    let text = token.span.slice(ctx.source);

    literals
        .iter()
        .any(|&(id, lit)| lit.len() == len && text == lit && token_matches(ctx, token, id))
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
        RuleStep::Alt(branches) => collect_alt_start_tokens(branches, patterns, visited_patterns, out),
        RuleStep::Optional(inner) | RuleStep::ZeroOrMore(inner) => {
            collect_step_start_tokens(inner, patterns, visited_patterns, out);

            true
        }
        RuleStep::OneOrMore(inner) | RuleStep::Capture { inner, .. } => {
            collect_step_start_tokens(inner, patterns, visited_patterns, out)
        }
        RuleStep::Pattern(index) => collect_pattern_start_tokens(*index, patterns, visited_patterns, out),
    }
}

fn collect_alt_start_tokens(
    branches: &[RuleStep],
    patterns: &[RuleStep],
    visited_patterns: &mut BTreeSet<usize>,
    out: &mut BTreeSet<TokenId>,
) -> bool {
    let mut nullable = false;

    for branch in branches {
        nullable |= collect_step_start_tokens(branch, patterns, visited_patterns, out);
    }

    nullable
}

fn collect_pattern_start_tokens(
    index: usize,
    patterns: &[RuleStep],
    visited_patterns: &mut BTreeSet<usize>,
    out: &mut BTreeSet<TokenId>,
) -> bool {
    let Some(body) = patterns.get(index) else {
        return true;
    };

    if !visited_patterns.insert(index) {
        return true;
    }

    let nullable = collect_step_start_tokens(body, patterns, visited_patterns, out);

    visited_patterns.remove(&index);

    nullable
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
        self.undo_captures_to(frame.capture_undo_len);
        self.undo_active_to(frame.active_undo_len);

        Some(frame.cont)
    }

    fn undo_captures_to(&mut self, target_len: usize) {
        while self.capture_undo.len() > target_len {
            let (name, prev, prev_is_int) = self.capture_undo.pop().expect("undo entry exists");

            match prev {
                Some(span) => self.state.captures.insert(name.to_string(), span),
                None => self.state.captures.remove(name),
            };

            if prev_is_int {
                self.state.int_captures.insert(name.to_string());
            } else {
                self.state.int_captures.remove(name);
            }
        }
    }

    fn undo_active_to(&mut self, target_len: usize) {
        while self.active_undo.len() > target_len {
            match self.active_undo.pop().expect("undo entry exists") {
                ActiveUndo::Push => {
                    let _ = self.state.active_patterns.pop();
                }
                ActiveUndo::Pop(entry) => self.state.active_patterns.push(entry),
            }
        }
    }
}

/// Returns `true` when `source[start..end]` contains only whitespace and ignored comments.
pub(super) fn is_trivia_gap(source: &str, start: usize, end: usize, ignore: IgnoreRules<'_>) -> bool {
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
    let mut machine = MatchMachine::new(state);
    // Explicit heap stacks avoid call-stack overflows on long repetitions and sequences.
    loop {
        let Some(first) = cont.pop() else {
            return Some(machine.state);
        };

        if !dispatch_cont(ctx, &mut cont, &mut machine, first) {
            cont = machine.backtrack()?;
        }
    }
}

fn dispatch_cont<'c>(
    ctx: MatchCtx<'c>,
    cont: &mut Vec<Cont<'c>>,
    machine: &mut MatchMachine<'c>,
    first: Cont<'c>,
) -> bool {
    match first {
        Cont::Step(RuleStep::Token(id)) => step_token(ctx, &mut machine.state, id),
        Cont::Step(RuleStep::Delim { open, close }) => step_delim(ctx, &mut machine.state, open, close),
        Cont::Step(RuleStep::Skip) => step_skip(ctx, cont, &mut machine.state),
        Cont::Step(RuleStep::Seq(items)) => {
            cont.extend(items.iter().rev().map(Cont::Step));

            true
        }
        Cont::Step(RuleStep::Alt(branches)) => step_alt(cont, machine, branches),
        Cont::Step(RuleStep::Optional(inner)) => step_optional(cont, machine, inner),
        Cont::Step(RuleStep::ZeroOrMore(inner)) => step_zero_or_more(cont, machine, inner),
        Cont::Step(RuleStep::OneOrMore(inner)) => step_one_or_more(cont, machine, inner),
        Cont::Step(RuleStep::Pattern(id)) => step_pattern(cont, machine, ctx.patterns, *id),
        Cont::Repeat { inner, min_tok } => step_repeat(cont, machine, inner, min_tok),
        Cont::Step(RuleStep::Capture { name, inner }) => step_capture(cont, machine, name, inner),
        Cont::ExitCapture { name, start_tok } => exit_capture(ctx, machine, name, start_tok),
        Cont::ExitPattern => exit_pattern(machine),
        Cont::EndAt(end_idx) => machine.state.tok_idx == end_idx,
        Cont::Step(RuleStep::Lookahead { negated, inner }) => step_lookahead(ctx, &machine.state, inner, *negated),
        Cont::Step(RuleStep::Lookbehind { negated, inner }) => step_lookbehind(ctx, &machine.state, inner, *negated),
    }
}

fn step_optional<'c>(cont: &mut Vec<Cont<'c>>, machine: &mut MatchMachine<'c>, inner: &'c RuleStep) -> bool {
    machine.save_fallback(cont.clone());
    cont.push(Cont::Step(inner));

    true
}

fn step_zero_or_more<'c>(cont: &mut Vec<Cont<'c>>, machine: &mut MatchMachine<'c>, inner: &'c RuleStep) -> bool {
    machine.save_fallback(cont.clone());

    step_one_or_more(cont, machine, inner)
}

fn step_one_or_more<'c>(cont: &mut Vec<Cont<'c>>, machine: &MatchMachine<'c>, inner: &'c RuleStep) -> bool {
    cont.push(Cont::Repeat {
        inner,
        min_tok: machine.state.tok_idx + 1,
    });
    cont.push(Cont::Step(inner));

    true
}

fn step_capture<'c>(cont: &mut Vec<Cont<'c>>, machine: &MatchMachine<'c>, name: &'c str, inner: &'c RuleStep) -> bool {
    cont.push(Cont::ExitCapture {
        name,
        start_tok: machine.state.tok_idx,
    });
    cont.push(Cont::Step(inner));

    true
}

fn exit_pattern(machine: &mut MatchMachine<'_>) -> bool {
    if let Some(entry) = machine.state.active_patterns.pop() {
        machine.active_undo.push(ActiveUndo::Pop(entry));
    }

    true
}

fn step_lookahead<'c>(ctx: MatchCtx<'c>, state: &MatchState, inner: &'c RuleStep, negated: bool) -> bool {
    let probe = MatchState {
        tok_idx: state.tok_idx,
        require_ws: state.require_ws,
        matched: Vec::new(),
        captures: BTreeMap::new(),
        int_captures: BTreeSet::new(),
        active_patterns: state.active_patterns.clone(),
    };

    match_cont(ctx, vec![Cont::Step(inner)], probe).is_some() != negated
}

fn step_lookbehind<'c>(ctx: MatchCtx<'c>, state: &MatchState, inner: &'c RuleStep, negated: bool) -> bool {
    let gap_policy = if state.require_ws {
        LookbehindGap::Skip
    } else {
        LookbehindGap::RequireTrivia
    };

    let target = LookbehindTarget {
        end_idx: state.tok_idx,
        gap_policy,
        active_patterns: &state.active_patterns,
    };

    matches_lookbehind(ctx, inner, target) != negated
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

    let Some(close_idx) = find_matching_close(tokens, state.tok_idx + 1, *open, *close) else {
        return false;
    };

    let span = Span::new(tokens[state.tok_idx].span.start, tokens[close_idx].span.end);

    state.matched.push(MatchedStep::Token { token_id: *open, span });
    state.tok_idx = close_idx + 1;
    state.require_ws = true;

    true
}

fn find_matching_close(tokens: &[Token], start_idx: usize, open: TokenId, close: TokenId) -> Option<usize> {
    let mut depth = 1usize;

    for (idx, token) in tokens.iter().enumerate().skip(start_idx) {
        if token.id == open {
            depth += 1;
        } else if token.id == close {
            depth -= 1;

            if depth == 0 {
                return Some(idx);
            }
        }
    }

    None
}

fn step_skip(ctx: MatchCtx<'_>, cont: &mut Vec<Cont<'_>>, state: &mut MatchState) -> bool {
    let Some(&anchor_step) = cont.last() else {
        return false;
    };

    let (anchor_id, consume_anchor) = match anchor_step {
        Cont::Step(RuleStep::Token(anchor_id)) => (*anchor_id, true),
        Cont::Step(RuleStep::Delim { open, .. }) => (*open, false),
        Cont::Step(RuleStep::Capture { inner, .. }) => match inner.as_ref() {
            RuleStep::Token(anchor_id) => (*anchor_id, false),
            RuleStep::Delim { open, .. } => (*open, false),
            _ => return false,
        },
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

enum LookbehindGap {
    Skip,
    RequireTrivia,
}

struct LookbehindTarget<'a> {
    end_idx: usize,
    gap_policy: LookbehindGap,
    active_patterns: &'a [(usize, usize)],
}

/// Checks whether `inner` matches ending immediately before token index `target.end_idx`.
fn matches_lookbehind(ctx: MatchCtx<'_>, inner: &RuleStep, target: LookbehindTarget<'_>) -> bool {
    let check_boundary = matches!(target.gap_policy, LookbehindGap::RequireTrivia)
        && target.end_idx > 0
        && target.end_idx < ctx.tokens.len();
    let boundary_is_trivia = !check_boundary
        || is_trivia_gap(
            ctx.source,
            ctx.tokens[target.end_idx - 1].span.end as usize,
            ctx.tokens[target.end_idx].span.start as usize,
            ctx.ignore,
        );

    let probe_from = |start_idx: usize| {
        if start_idx < target.end_idx && !boundary_is_trivia {
            return false;
        }

        let probe = MatchState {
            tok_idx: start_idx,
            require_ws: false,
            matched: Vec::new(),
            captures: BTreeMap::new(),
            int_captures: BTreeSet::new(),
            active_patterns: target.active_patterns.to_vec(),
        };

        match_cont(ctx, vec![Cont::EndAt(target.end_idx), Cont::Step(inner)], probe).is_some()
    };

    if let Some(len) = fixed_token_len(inner) {
        return target.end_idx >= len && probe_from(target.end_idx - len);
    }

    (0..=target.end_idx).rev().any(probe_from)
}

fn fixed_token_len(step: &RuleStep) -> Option<usize> {
    match step {
        RuleStep::Token(_) => Some(1),
        RuleStep::Lookahead { .. } | RuleStep::Lookbehind { .. } => Some(0),
        RuleStep::Seq(items) => items.iter().try_fold(0usize, |sum, item| {
            fixed_token_len(item).and_then(|len| sum.checked_add(len))
        }),
        RuleStep::Alt(branches) => fixed_alt_len(branches),
        _ => None,
    }
}

fn fixed_alt_len(branches: &[RuleStep]) -> Option<usize> {
    let mut iter = branches.iter();
    let first = fixed_token_len(iter.next()?)?;

    iter.all(|branch| fixed_token_len(branch) == Some(first))
        .then_some(first)
}
