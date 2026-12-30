// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Evaluation helpers for operators, quantifiers, and string methods.
use std::collections::BTreeMap;

use super::super::{RuleStep, TokenDef};
use super::{EvalCtx, Value, WhereExpr};
use crate::lexer::strip_outer_delimiters;
use crate::split_top_level;
use crate::{CmpOp, QuantifierKind, Span, StringMethod, lex_literals_ignoring, resolve_path, wildcard_match};

pub(super) fn eval_capture(name: &str, ctx: EvalCtx<'_>) -> Result<Value, String> {
    if let Some(val) = ctx.values.and_then(|map| map.get(name)) {
        return Ok(val.clone());
    }

    ctx.captures
        .get(name)
        .map(|span| Value::Str(span.slice(ctx.source).to_string()))
        .ok_or_else(|| format!("unbound capture '{name}'"))
}

pub(super) fn eval_in(
    value: &WhereExpr,
    items: &[WhereExpr],
    negated: bool,
    ctx: EvalCtx<'_>,
) -> Result<Value, String> {
    let needle = value.eval_with(ctx)?;
    let mut found = false;

    for item in items {
        if eval_compare(CmpOp::Eq, needle.clone(), item.eval_with(ctx)?)? {
            found = true;

            break;
        }
    }

    Ok(Value::Bool(found != negated))
}

pub(super) struct PatternSearch<'a> {
    pub(super) target: &'a str,
    pub(super) steps: &'a [RuleStep],
    pub(super) tokens: &'a [TokenDef],
    pub(super) patterns: &'a [RuleStep],
}

pub(super) struct QuantifySpec<'a> {
    pub(super) kind: QuantifierKind,
    pub(super) var: &'a str,
    pub(super) target: &'a str,
    pub(super) separator: &'a str,
    pub(super) predicate: &'a WhereExpr,
}

pub(super) fn eval_contains(search: PatternSearch<'_>, negated: bool, ctx: EvalCtx<'_>) -> Result<Value, String> {
    let text = contains_target_text(&ctx, search.target)?;
    let inner = strip_outer_delimiters(&text);
    let stream = lex_literals_ignoring(inner, search.tokens, ctx.ignore);
    let found = (0..stream.len()).any(|start| {
        let match_ctx = crate::eval::MatchCtx {
            tokens: stream.tokens(),
            token_defs: search.tokens,
            patterns: search.patterns,
            ignore: ctx.ignore,
            source: inner,
        };

        crate::eval::match_from(match_ctx, start, search.steps).is_some_and(|state| state.tok_idx > start)
    });

    Ok(Value::Bool(if negated { !found } else { found }))
}

pub(super) fn eval_count(search: PatternSearch<'_>, ctx: EvalCtx<'_>) -> Result<Value, String> {
    let text = contains_target_text(&ctx, search.target)?;
    let inner = strip_outer_delimiters(&text);
    let stream = lex_literals_ignoring(inner, search.tokens, ctx.ignore);
    let match_ctx = crate::eval::MatchCtx {
        tokens: stream.tokens(),
        token_defs: search.tokens,
        patterns: search.patterns,
        ignore: ctx.ignore,
        source: inner,
    };

    let mut count = 0i64;
    let mut idx = 0;

    while idx < stream.len() {
        if let Some(state) = crate::eval::match_from(match_ctx, idx, search.steps)
            && state.tok_idx > idx
        {
            count += 1;
            idx = state.tok_idx;

            continue;
        }

        idx += 1;
    }

    Ok(Value::Int(count))
}

pub(super) fn eval_quantify(spec: QuantifySpec<'_>, ctx: EvalCtx<'_>) -> Result<Value, String> {
    let text = contains_target_text(&ctx, spec.target)?;
    let items = split_top_level(&text, spec.separator, ctx.ignore);
    let mut scoped_values = ctx.values.cloned().unwrap_or_default();

    for item in items {
        scoped_values.insert(spec.var.to_string(), Value::Str(item.to_string()));
        let item_ctx = EvalCtx {
            captures: ctx.captures,
            values: Some(&scoped_values),
            source: ctx.source,
            ignore: ctx.ignore,
            patterns: ctx.patterns,
            cross_facts: ctx.cross_facts,
        };

        let matched = spec.predicate.eval_with(item_ctx)?.into_bool()?;

        match spec.kind {
            QuantifierKind::All if !matched => return Ok(Value::Bool(false)),
            QuantifierKind::Any if matched => return Ok(Value::Bool(true)),
            QuantifierKind::None if matched => return Ok(Value::Bool(false)),
            _ => {}
        }
    }

    Ok(Value::Bool(!matches!(spec.kind, QuantifierKind::Any)))
}

pub(super) struct QuantifyPatternSpec<'a> {
    pub(super) kind: QuantifierKind,
    pub(super) var: &'a str,
    pub(super) target: &'a str,
    pub(super) steps: &'a [RuleStep],
    pub(super) tokens: &'a [TokenDef],
    pub(super) patterns: &'a [RuleStep],
    pub(super) predicate: &'a WhereExpr,
}

pub(super) fn eval_quantify_pattern(spec: QuantifyPatternSpec<'_>, ctx: EvalCtx<'_>) -> Result<Value, String> {
    let text = contains_target_text(&ctx, spec.target)?;
    let inner = strip_outer_delimiters(&text);
    let stream = lex_literals_ignoring(inner, spec.tokens, ctx.ignore);
    let match_ctx = crate::eval::MatchCtx {
        tokens: stream.tokens(),
        token_defs: spec.tokens,
        patterns: spec.patterns,
        ignore: ctx.ignore,
        source: inner,
    };

    let mut scoped_values = ctx.values.cloned().unwrap_or_default();
    let mut idx = 0;

    while idx < stream.len() {
        let Some(state) = crate::eval::match_from(match_ctx, idx, spec.steps).filter(|state| state.tok_idx > idx)
        else {
            idx += 1;

            continue;
        };

        let match_span = Span::new(
            stream.tokens()[idx].span.start,
            stream.tokens()[state.tok_idx - 1].span.end,
        );

        bind_pattern_match(spec.var, match_span, &state, inner, &mut scoped_values);
        let item_ctx = EvalCtx {
            captures: ctx.captures,
            values: Some(&scoped_values),
            source: ctx.source,
            ignore: ctx.ignore,
            patterns: ctx.patterns,
            cross_facts: ctx.cross_facts,
        };

        let matched = spec.predicate.eval_with(item_ctx)?.into_bool()?;

        match spec.kind {
            QuantifierKind::All if !matched => return Ok(Value::Bool(false)),
            QuantifierKind::Any if matched => return Ok(Value::Bool(true)),
            QuantifierKind::None if matched => return Ok(Value::Bool(false)),
            _ => {}
        }

        idx = state.tok_idx;
    }

    Ok(Value::Bool(!matches!(spec.kind, QuantifierKind::Any)))
}

fn bind_pattern_match(
    var: &str,
    match_span: Span,
    state: &crate::eval::MatchState,
    inner: &str,
    values: &mut BTreeMap<String, Value>,
) {
    values.insert(var.to_string(), Value::Str(match_span.slice(inner).to_string()));

    for (cap, cap_span) in &state.captures {
        let raw = cap_span.slice(inner).to_string();
        let val = if state.int_captures.contains(cap) {
            Value::IntText(raw)
        } else {
            Value::Str(raw)
        };

        values.insert(format!("{var}.{cap}"), val);
    }
}

pub(super) fn eval_item(target: &str, separator: &str, index: &WhereExpr, ctx: EvalCtx<'_>) -> Result<Value, String> {
    let text = contains_target_text(&ctx, target)?;
    let idx = match index.eval_with(ctx)? {
        Value::Int(num) => num,
        Value::IntText(raw) => parse_int_value(&raw)?,
        other => return Err(format!("item requires an integer index, got '{other:?}'")),
    };

    let items = split_top_level(&text, separator, ctx.ignore);
    let resolved = if idx < 0 { idx + items.len() as i64 } else { idx };
    let item = usize::try_from(resolved).ok().and_then(|pos| items.get(pos)).copied();

    Ok(Value::Str(item.unwrap_or_default().to_string()))
}

pub(super) fn eval_concat(left: Value, right: Value) -> Result<Value, String> {
    match (left, right) {
        (Value::Str(lhs), Value::Str(rhs))
        | (Value::IntText(lhs), Value::Str(rhs))
        | (Value::Str(lhs), Value::IntText(rhs)) => Ok(Value::Str(format!("{lhs}{rhs}"))),
        (Value::Int(lhs), Value::Int(rhs)) => checked_add(lhs, rhs),
        (Value::IntText(lhs), Value::Int(rhs)) => checked_add(parse_int_value(&lhs)?, rhs),
        (Value::Int(lhs), Value::IntText(rhs)) => checked_add(lhs, parse_int_value(&rhs)?),
        (Value::IntText(lhs), Value::IntText(rhs)) => checked_add(parse_int_value(&lhs)?, parse_int_value(&rhs)?),
        (lhs, rhs) => Err(format!("cannot apply '+' to '{lhs:?}' and '{rhs:?}'")),
    }
}

pub(super) fn eval_sub(left: Value, right: Value) -> Result<Value, String> {
    match (left, right) {
        (Value::Int(lhs), Value::Int(rhs)) => checked_sub(lhs, rhs),
        (Value::IntText(lhs), Value::Int(rhs)) => checked_sub(parse_int_value(&lhs)?, rhs),
        (Value::Int(lhs), Value::IntText(rhs)) => checked_sub(lhs, parse_int_value(&rhs)?),
        (Value::IntText(lhs), Value::IntText(rhs)) => checked_sub(parse_int_value(&lhs)?, parse_int_value(&rhs)?),
        (lhs, rhs) => Err(format!("cannot apply '-' to '{lhs:?}' and '{rhs:?}'")),
    }
}

/// Applies a built-in string helper method to `text`.
pub fn apply_string_method(method: StringMethod, text: &str, args: &[Value]) -> Result<Value, String> {
    match method {
        StringMethod::Unquote => Ok(Value::Str(unquote_text(text).to_string())),
        StringMethod::Trim => Ok(Value::Str(text.trim().to_string())),
        StringMethod::Lower => Ok(Value::Str(text.to_lowercase())),
        StringMethod::StartsWith => Ok(Value::Bool(text.starts_with(str_arg(args, 0, "startsWith")?))),
        StringMethod::EndsWith => Ok(Value::Bool(text.ends_with(str_arg(args, 0, "endsWith")?))),
        StringMethod::Compact => Ok(Value::Str(text.chars().filter(|ch| !ch.is_whitespace()).collect())),
        StringMethod::First => {
            let sep = separator(args, "first")?;

            Ok(Value::Str(
                text.split_once(sep).map_or(text, |(head, _)| head).to_string(),
            ))
        }
        StringMethod::Last => {
            let sep = separator(args, "last")?;

            Ok(Value::Str(
                text.rsplit_once(sep).map_or(text, |(_, tail)| tail).to_string(),
            ))
        }
        StringMethod::Parts => Ok(Value::Int(text.split(separator(args, "parts")?).count() as i64)),
        StringMethod::Includes => Ok(Value::Bool(text.contains(str_arg(args, 0, "includes")?))),
        StringMethod::Length => Ok(Value::Int(text.chars().count() as i64)),
        StringMethod::Replace => replace_all(text, str_arg(args, 0, "replace")?, str_arg(args, 1, "replace")?),
        StringMethod::Matches => Ok(Value::Bool(wildcard_match(str_arg(args, 0, "matches")?, text))),
        StringMethod::Part => part_at(text, separator(args, "part")?, int_arg(args, 1, "part")?),
        StringMethod::ResolvePath => Ok(Value::Str(resolve_path(text, str_arg(args, 0, "resolvePath")?))),
        StringMethod::Indent => Ok(Value::Str(indent_lines(text, str_arg(args, 0, "indent")?))),
    }
}

pub(super) fn template_values(ctx: &EvalCtx<'_>) -> BTreeMap<String, Value> {
    let mut values: BTreeMap<String, Value> = ctx
        .captures
        .iter()
        .map(|(k, span)| (k.clone(), Value::Str(span.slice(ctx.source).to_string())))
        .collect();

    if let Some(pre) = ctx.values {
        for (k, v) in pre {
            values.insert(k.clone(), v.clone());
        }
    }

    values
}

/// Resolves the text searched by `contains`: a rule capture, or a fact field value in `for each` rules.
pub(super) fn contains_target_text(ctx: &EvalCtx<'_>, target: &str) -> Result<String, String> {
    if let Some(span) = ctx.captures.get(target) {
        return Ok(span.slice(ctx.source).to_string());
    }

    match ctx.values.and_then(|values| values.get(target)) {
        Some(Value::Str(text) | Value::IntText(text)) => Ok(text.clone()),
        _ => Err(format!("unbound capture '{target}'")),
    }
}

fn replace_all(text: &str, from: &str, to: &str) -> Result<Value, String> {
    if from.is_empty() {
        return Err("replace requires a non-empty text to replace".to_string());
    }

    Ok(Value::Str(text.replace(from, to)))
}

/// Prepends `prefix` to every non-empty line while preserving line endings (`\n` and `\r\n`).
fn indent_lines(text: &str, prefix: &str) -> String {
    if prefix.is_empty() {
        return text.to_string();
    }

    let mut output = String::with_capacity(text.len());

    for segment in text.split_inclusive('\n') {
        let content = segment.trim_end_matches(['\r', '\n']);

        if !content.trim().is_empty() {
            output.push_str(prefix);
        }

        output.push_str(segment);
    }

    output
}

fn part_at(text: &str, sep: &str, index: i64) -> Result<Value, String> {
    let parts: Vec<&str> = text.split(sep).collect();
    let resolved = if index < 0 { index + parts.len() as i64 } else { index };
    let part = usize::try_from(resolved).ok().and_then(|idx| parts.get(idx)).copied();

    Ok(Value::Str(part.unwrap_or_default().to_string()))
}

fn str_arg<'a>(args: &'a [Value], index: usize, method: &str) -> Result<&'a str, String> {
    match args.get(index) {
        Some(Value::Str(text) | Value::IntText(text)) => Ok(text),
        other => Err(format!("{method} requires a string argument, got '{other:?}'")),
    }
}

fn int_arg(args: &[Value], index: usize, method: &str) -> Result<i64, String> {
    match args.get(index) {
        Some(Value::Int(num)) => Ok(*num),
        Some(Value::IntText(raw)) => parse_int_value(raw),
        other => Err(format!("{method} requires an integer argument, got '{other:?}'")),
    }
}

fn separator<'a>(args: &'a [Value], method: &str) -> Result<&'a str, String> {
    match str_arg(args, 0, method)? {
        "" => Err(format!("{method} requires a non-empty separator argument")),
        sep => Ok(sep),
    }
}

fn unquote_text(text: &str) -> &str {
    let mut chars = text.chars();
    let (Some(first), Some(last)) = (chars.next(), chars.next_back()) else {
        return text;
    };

    if first == last && matches!(first, '"' | '\'' | '`') {
        &text[first.len_utf8()..text.len() - last.len_utf8()]
    } else {
        text
    }
}

fn parse_int_value(raw: &str) -> Result<i64, String> {
    raw.parse::<i64>()
        .map_err(|_| format!("integer overflow parsing '{raw}' as i64"))
}

fn checked_add(lhs: i64, rhs: i64) -> Result<Value, String> {
    lhs.checked_add(rhs)
        .map(Value::Int)
        .ok_or_else(|| format!("integer overflow in '{lhs} + {rhs}'"))
}

fn checked_sub(lhs: i64, rhs: i64) -> Result<Value, String> {
    lhs.checked_sub(rhs)
        .map(Value::Int)
        .ok_or_else(|| format!("integer overflow in '{lhs} - {rhs}'"))
}

pub(super) fn eval_compare(op: CmpOp, lhs: Value, rhs: Value) -> Result<bool, String> {
    match (lhs, rhs) {
        (Value::Int(a), Value::Int(b)) => Ok(apply_ord(op, a.cmp(&b))),
        (Value::IntText(a), Value::IntText(b)) => compare_int_texts(op, &a, &b),
        (Value::Str(a) | Value::IntText(a), Value::Int(b)) => Ok(apply_ord(op, parse_cmp_int(&a)?.cmp(&b))),
        (Value::Int(a), Value::Str(b) | Value::IntText(b)) => Ok(apply_ord(op, a.cmp(&parse_cmp_int(&b)?))),
        (Value::Bool(a), Value::Bool(b)) => compare_bools(op, a, b),
        (Value::Str(a) | Value::IntText(a), Value::Bool(b)) => compare_bools(op, parse_cmp_bool(&a)?, b),
        (Value::Bool(a), Value::Str(b) | Value::IntText(b)) => compare_bools(op, a, parse_cmp_bool(&b)?),
        (Value::Str(a) | Value::IntText(a), Value::Str(b) | Value::IntText(b)) => Ok(apply_ord(op, a.cmp(&b))),
        (left, right) => Err(format!("cannot compare '{left:?}' with '{right:?}'")),
    }
}

fn compare_int_texts(op: CmpOp, a: &str, b: &str) -> Result<bool, String> {
    if matches!(op, CmpOp::Eq | CmpOp::NotEq) {
        return Ok(apply_ord(op, a.cmp(b)));
    }

    Ok(apply_ord(op, parse_int_value(a)?.cmp(&parse_int_value(b)?)))
}

fn compare_bools(op: CmpOp, a: bool, b: bool) -> Result<bool, String> {
    match op {
        CmpOp::Eq => Ok(a == b),
        CmpOp::NotEq => Ok(a != b),
        _ => Err("ordering operators cannot be applied to booleans".to_string()),
    }
}

fn parse_cmp_int(raw: &str) -> Result<i64, String> {
    raw.parse::<i64>()
        .map_err(|_| format!("cannot compare '{raw}' as integer"))
}

fn parse_cmp_bool(raw: &str) -> Result<bool, String> {
    raw.parse::<bool>()
        .map_err(|_| format!("cannot compare '{raw}' as boolean"))
}

fn apply_ord(op: CmpOp, ord: std::cmp::Ordering) -> bool {
    match op {
        CmpOp::Eq => ord.is_eq(),
        CmpOp::NotEq => ord.is_ne(),
        CmpOp::Lt => ord.is_lt(),
        CmpOp::LtEq => ord.is_le(),
        CmpOp::Gt => ord.is_gt(),
        CmpOp::GtEq => ord.is_ge(),
    }
}
