// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Compiled message and `why` templates supporting `{name}` interpolation and `{{`/`}}` escapes.
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use super::{LowerError, Value, apply_string_method};
use crate::{Span, StringMethod};

/// Argument passed to a chained string helper call inside a template placeholder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemplateArg {
    /// Literal quoted string or integer value.
    Literal(Value),

    /// Leading horizontal whitespace (`' '` / `'\t'`) of the line containing `target.start`.
    LineIndent {
        /// Capture binding name whose start offset anchors the line scan.
        target: String,
    },

    /// Leading horizontal whitespace (`' '` / `'\t'`) of the first non-empty line below `target`.
    NextIndent {
        /// Capture binding name whose end offset anchors the downward scan.
        target: String,

        /// Fallback returned when no non-empty line follows `target`.
        fallback: String,
    },
}

/// Single chained string helper call inside a template placeholder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateCall {
    /// Helper method invoked on the current string value.
    pub method: StringMethod,

    /// Arguments (literal values or `next_indent(...)` calls), in call order.
    pub args: Vec<TemplateArg>,
}

/// Single segment of a compiled [`MessageTemplate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemplatePart {
    /// Literal text emitted verbatim (including `[...]` and unescaped braces).
    Literal(String),

    /// Capture placeholder `{name}` with optional chained string helper calls.
    Placeholder {
        /// Capture binding name.
        name: String,

        /// Chained string helper calls applied in order.
        calls: Vec<TemplateCall>,
    },

    /// Leading horizontal whitespace (`' '` / `'\t'`) of the line containing `target.start`.
    LineIndent {
        /// Capture binding name whose start offset anchors the line scan.
        target: String,
    },
}

/// Validated template used to format diagnostic `message` and `why` strings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageTemplate {
    parts: Vec<TemplatePart>,
}

impl MessageTemplate {
    /// Builds a plain literal template with no placeholders.
    pub fn literal(text: impl Into<String>) -> Self {
        Self {
            parts: vec![TemplatePart::Literal(text.into())],
        }
    }

    /// Parses and validates `raw`, ensuring every `{name}` placeholder exists in `allowed`.
    pub fn compile(raw: &str, allowed: &BTreeSet<String>, span: Span) -> Result<Self, LowerError> {
        let mut parts = Vec::new();
        let mut literal = String::new();
        let mut chars = raw.chars().peekable();

        while let Some(ch) = chars.next() {
            match ch {
                '{' if chars.peek() == Some(&'{') => push_escaped(&mut chars, '{', &mut literal),
                '}' if chars.peek() == Some(&'}') => push_escaped(&mut chars, '}', &mut literal),
                '}' => {
                    return Err(LowerError::new(
                        "unmatched '}' in message template; escape with '}}'",
                        span,
                    ));
                }
                '{' => {
                    flush_literal(&mut parts, &mut literal);
                    parts.push(compile_placeholder(&mut chars, allowed, span)?);
                }
                other => literal.push(other),
            }
        }

        flush_literal(&mut parts, &mut literal);

        Ok(Self { parts })
    }

    /// Renders this template by substituting `{name}` placeholders from `captures` in `source`.
    pub fn render(&self, captures: &BTreeMap<String, Span>, source: &str) -> String {
        let values: BTreeMap<String, Value> = captures
            .iter()
            .map(|(k, span)| (k.clone(), Value::Str(span.slice(source).to_string())))
            .collect();
        let ctx = RenderCtx {
            values: &values,
            captures: Some((captures, source)),
        };

        self.render_with_ctx(ctx)
    }

    /// Renders this template by substituting `{name}` placeholders from pre-evaluated `values`.
    pub fn render_values(&self, values: &BTreeMap<String, Value>) -> String {
        let ctx = RenderCtx { values, captures: None };

        self.render_with_ctx(ctx)
    }

    fn render_with_ctx(&self, ctx: RenderCtx<'_>) -> String {
        let mut output = String::new();

        for part in &self.parts {
            render_part_lenient(part, ctx, &mut output);
        }

        output
    }

    /// Renders this template by substituting `{name}` placeholders from pre-evaluated `values`,
    /// failing on unbound placeholders or invalid method calls.
    pub fn try_render_values(&self, values: &BTreeMap<String, Value>) -> Result<String, String> {
        let mut output = String::new();

        for part in &self.parts {
            render_part_strict(part, values, &mut output)?;
        }

        Ok(output)
    }

    /// Returns the placeholder binding names referenced by this template.
    pub fn placeholder_names(&self) -> impl Iterator<Item = &str> {
        self.parts.iter().filter_map(|part| match part {
            TemplatePart::Placeholder { name, .. } => Some(name.as_str()),
            TemplatePart::LineIndent { target } => Some(target.as_str()),
            TemplatePart::Literal(_) => None,
        })
    }

    /// Returns the compiled template segments.
    pub fn parts(&self) -> &[TemplatePart] {
        &self.parts
    }

    /// Reconstructs the template text with `{name}` placeholders preserved for human-readable inspection.
    pub fn display_text(&self) -> String {
        let mut output = String::new();

        for part in &self.parts {
            push_part_display(part, &mut output);
        }

        output
    }
}

fn push_escaped(chars: &mut std::iter::Peekable<std::str::Chars<'_>>, ch: char, literal: &mut String) {
    let _ = chars.next();

    literal.push(ch);
}

fn compile_placeholder(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    allowed: &BTreeSet<String>,
    span: Span,
) -> Result<TemplatePart, LowerError> {
    let expr_text = read_placeholder(chars, span)?;
    let trimmed = expr_text.trim();

    if let Some(target) = parse_line_indent_call(trimmed, span)? {
        if !allowed.contains(&target) {
            return Err(LowerError::new(
                format!("unknown capture '{target}' in 'line_indent'"),
                span,
            ));
        }

        return Ok(TemplatePart::LineIndent { target });
    }

    if allowed.contains(trimmed) {
        return Ok(TemplatePart::Placeholder {
            name: trimmed.to_string(),
            calls: Vec::new(),
        });
    }

    let (name, calls) = parse_placeholder_expr(&expr_text, span)?;

    if !allowed.contains(&name) {
        return Err(LowerError::new(
            format!("unknown placeholder '{{{name}}}' in message template"),
            span,
        ));
    }

    validate_call_args(&calls, allowed, span)?;

    Ok(TemplatePart::Placeholder { name, calls })
}

fn validate_call_args(calls: &[TemplateCall], allowed: &BTreeSet<String>, span: Span) -> Result<(), LowerError> {
    for call in calls {
        for arg in &call.args {
            match arg {
                TemplateArg::LineIndent { target } if !allowed.contains(target) => {
                    return Err(LowerError::new(
                        format!("unknown capture '{target}' in 'line_indent'"),
                        span,
                    ));
                }
                TemplateArg::NextIndent { target, .. } if !allowed.contains(target) => {
                    return Err(LowerError::new(
                        format!("unknown capture '{target}' in 'next_indent'"),
                        span,
                    ));
                }
                _ => {}
            }
        }
    }

    Ok(())
}

#[derive(Clone, Copy)]
struct RenderCtx<'a> {
    values: &'a BTreeMap<String, Value>,
    captures: Option<(&'a BTreeMap<String, Span>, &'a str)>,
}

fn render_part_lenient(part: &TemplatePart, ctx: RenderCtx<'_>, output: &mut String) {
    match part {
        TemplatePart::Literal(text) => output.push_str(text),
        TemplatePart::LineIndent { target } => {
            if let Some((captures, source)) = ctx.captures
                && let Some(span) = captures.get(target)
            {
                output.push_str(&line_indent_of(source, span.start as usize));
            }
        }
        TemplatePart::Placeholder { name, calls } => {
            let Some(initial) = ctx.values.get(name) else {
                return;
            };

            let current = apply_calls_lenient(initial.clone(), calls, ctx);

            push_value(current, output);
        }
    }
}

fn apply_calls_lenient(mut current: Value, calls: &[TemplateCall], ctx: RenderCtx<'_>) -> Value {
    for call in calls {
        let (Value::Str(ref text) | Value::IntText(ref text)) = current else {
            break;
        };

        let args: Vec<Value> = call.args.iter().map(|arg| eval_arg_lenient(arg, ctx)).collect();
        let Ok(next) = apply_string_method(call.method, text, &args) else {
            break;
        };

        current = next;
    }

    current
}

fn eval_arg_lenient(arg: &TemplateArg, ctx: RenderCtx<'_>) -> Value {
    match arg {
        TemplateArg::Literal(value) => value.clone(),
        TemplateArg::LineIndent { target } => match ctx.captures {
            Some((captures, source)) => captures
                .get(target)
                .map_or_else(|| Value::Str(String::new()), |span| {
                    Value::Str(line_indent_of(source, span.start as usize))
                }),
            None => Value::Str(String::new()),
        },
        TemplateArg::NextIndent { target, fallback } => match ctx.captures {
            Some((captures, source)) => captures
                .get(target)
                .map_or_else(|| Value::Str(fallback.clone()), |span| {
                    Value::Str(next_indent_from(source, span.end as usize, fallback))
                }),
            None => Value::Str(fallback.clone()),
        },
    }
}

/// Returns the leading `' '` / `'\t'` sequence of the line containing `start_offset`.
fn line_indent_of(source: &str, start_offset: usize) -> String {
    let pos = start_offset.min(source.len());
    let line_start = source[..pos].rfind('\n').map_or(0, |idx| idx + 1);
    let rest = &source[line_start..];
    let indent_len = rest
        .bytes()
        .take_while(|byte| *byte == b' ' || *byte == b'\t')
        .count();

    rest[..indent_len].to_string()
}

/// Returns the leading `' '` / `'\t'` sequence of the first non-empty line below `start_offset`.
fn next_indent_from(source: &str, start_offset: usize, fallback: &str) -> String {
    let pos = start_offset.min(source.len());
    let Some(newline_rel) = source[pos..].find('\n') else {
        return fallback.to_string();
    };

    let mut cursor = pos + newline_rel + 1;

    while cursor < source.len() {
        let rest = &source[cursor..];
        let line_len = rest.find('\n').map_or(rest.len(), |idx| idx + 1);
        let content = rest[..line_len].trim_end_matches(['\r', '\n']);
        let indent_len = content
            .bytes()
            .take_while(|byte| *byte == b' ' || *byte == b'\t')
            .count();

        if indent_len < content.len() {
            return content[..indent_len].to_string();
        }

        cursor += line_len;
    }

    fallback.to_string()
}

fn render_part_strict(
    part: &TemplatePart,
    values: &BTreeMap<String, Value>,
    output: &mut String,
) -> Result<(), String> {
    match part {
        TemplatePart::Literal(text) => {
            output.push_str(text);

            Ok(())
        }
        TemplatePart::LineIndent { .. } => Err("line_indent requires a rule capture context".to_string()),
        TemplatePart::Placeholder { name, calls } => {
            let Some(initial) = values.get(name) else {
                return Err(format!("unbound placeholder '{{{name}}}' in format template"));
            };

            let current = apply_calls_strict(initial.clone(), calls)?;

            push_value(current, output);

            Ok(())
        }
    }
}

fn apply_calls_strict(mut current: Value, calls: &[TemplateCall]) -> Result<Value, String> {
    for call in calls {
        let (Value::Str(ref text) | Value::IntText(ref text)) = current else {
            return Err(format!("string method receiver must be a string, got '{current:?}'"));
        };

        let args = eval_args_strict(&call.args)?;

        current = apply_string_method(call.method, text, &args)?;
    }

    Ok(current)
}

fn eval_args_strict(args: &[TemplateArg]) -> Result<Vec<Value>, String> {
    args.iter()
        .map(|arg| match arg {
            TemplateArg::Literal(value) => Ok(value.clone()),
            TemplateArg::LineIndent { .. } => Err("line_indent requires a rule capture context".to_string()),
            TemplateArg::NextIndent { .. } => Err("next_indent requires a rule capture context".to_string()),
        })
        .collect()
}

fn push_value(value: Value, output: &mut String) {
    match value {
        Value::Str(text) | Value::IntText(text) => output.push_str(&text),
        Value::Int(num) => write!(output, "{num}").expect("writing to String cannot fail"),
        Value::Bool(flag) => output.push_str(if flag { "true" } else { "false" }),
    }
}

fn push_part_display(part: &TemplatePart, output: &mut String) {
    match part {
        TemplatePart::Literal(text) => output.push_str(text),
        TemplatePart::LineIndent { target } => {
            output.push_str("{line_indent(");
            output.push_str(target);
            output.push_str(")}");
        }
        TemplatePart::Placeholder { name, calls } => {
            output.push('{');
            output.push_str(name);

            for call in calls {
                push_call_display(call, output);
            }

            output.push('}');
        }
    }
}

fn push_call_display(call: &TemplateCall, output: &mut String) {
    output.push('.');
    output.push_str(call.method.name());
    output.push('(');

    for (idx, arg) in call.args.iter().enumerate() {
        if idx > 0 {
            output.push_str(", ");
        }

        push_arg_display(arg, output);
    }

    output.push(')');
}

fn push_arg_display(arg: &TemplateArg, output: &mut String) {
    match arg {
        TemplateArg::Literal(Value::Str(text)) => {
            output.push('"');
            output.push_str(text);
            output.push('"');
        }
        TemplateArg::Literal(Value::IntText(text)) => output.push_str(text),
        TemplateArg::Literal(Value::Int(num)) => write!(output, "{num}").expect("writing to String cannot fail"),
        TemplateArg::Literal(Value::Bool(flag)) => output.push_str(if *flag { "true" } else { "false" }),
        TemplateArg::LineIndent { target } => {
            output.push_str("line_indent(");
            output.push_str(target);
            output.push(')');
        }
        TemplateArg::NextIndent { target, fallback } => {
            output.push_str("next_indent(");
            output.push_str(target);

            if !fallback.is_empty() {
                output.push_str(", \"");
                output.push_str(fallback);
                output.push('"');
            }

            output.push(')');
        }
    }
}

/// Extracts placeholder binding names from a raw template string (best-effort for dependency detection).
pub(crate) fn extract_placeholder_names(raw: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut chars = raw.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '{' && chars.peek() == Some(&'{') {
            let _ = chars.next();

            continue;
        }

        if ch == '}' && chars.peek() == Some(&'}') {
            let _ = chars.next();

            continue;
        }

        if ch != '{' {
            continue;
        }

        if let Some(name) = read_placeholder_name(&mut chars) {
            names.insert(name);
        }
    }

    names
}

fn read_placeholder_name(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Option<String> {
    let dummy = Span::new(0, 0);
    let expr_text = read_placeholder(chars, dummy).ok()?;
    let (name, _) = parse_placeholder_expr(&expr_text, dummy).ok()?;

    Some(name)
}

fn flush_literal(parts: &mut Vec<TemplatePart>, literal: &mut String) {
    if !literal.is_empty() {
        parts.push(TemplatePart::Literal(std::mem::take(literal)));
    }
}

fn read_placeholder(chars: &mut std::iter::Peekable<std::str::Chars<'_>>, span: Span) -> Result<String, LowerError> {
    let mut name = String::new();

    for ch in chars.by_ref() {
        if ch != '}' {
            name.push(ch);

            continue;
        }

        if name.is_empty() {
            return Err(LowerError::new("empty placeholder '{}' in message template", span));
        }

        return Ok(name);
    }

    Err(LowerError::new(
        "unterminated '{' in message template; escape with '{{'",
        span,
    ))
}

/// Splits on `.` characters outside double-quoted arguments and parenthesized call arguments.
fn split_outside_quotes(raw: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut quoted = false;
    let mut paren_depth = 0usize;

    for (idx, ch) in raw.char_indices() {
        if ch == '"' {
            quoted = !quoted;

            continue;
        }

        if quoted {
            continue;
        }

        if ch == '(' {
            paren_depth += 1;
        } else if ch == ')' {
            paren_depth = paren_depth.saturating_sub(1);
        } else if ch == '.' && paren_depth == 0 {
            parts.push(&raw[start..idx]);
            start = idx + 1;
        }
    }

    parts.push(&raw[start..]);

    parts
}

fn split_outside_quotes_on(raw: &str, separator: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut quoted = false;
    let mut paren_depth = 0usize;

    for (idx, ch) in raw.char_indices() {
        if ch == '"' {
            quoted = !quoted;

            continue;
        }

        if quoted {
            continue;
        }

        if ch == '(' {
            paren_depth += 1;
        } else if ch == ')' {
            paren_depth = paren_depth.saturating_sub(1);
        } else if ch == separator && paren_depth == 0 {
            parts.push(&raw[start..idx]);
            start = idx + 1;
        }
    }

    parts.push(&raw[start..]);

    parts
}

/// Parses comma-separated call arguments: literal values or `next_indent(capture[, "fallback"])`.
fn parse_call_args(text: &str, span: Span) -> Result<Vec<TemplateArg>, LowerError> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }

    split_outside_quotes_on(text, ',')
        .into_iter()
        .map(|raw| parse_template_arg(raw.trim(), span))
        .collect()
}

fn parse_template_arg(raw: &str, span: Span) -> Result<TemplateArg, LowerError> {
    if let Some(target) = parse_line_indent_call(raw, span)? {
        return Ok(TemplateArg::LineIndent { target });
    }

    if let Some(rest) = raw.strip_prefix("next_indent")
        && let Some(inner) = rest.trim_start().strip_prefix('(')
        && let Some(arg_text) = inner.strip_suffix(')')
    {
        return parse_next_indent_arg(arg_text, span);
    }

    parse_literal(raw, span).map(TemplateArg::Literal)
}

fn parse_line_indent_call(raw: &str, span: Span) -> Result<Option<String>, LowerError> {
    let Some(rest) = raw.strip_prefix("line_indent") else {
        return Ok(None);
    };

    let Some(inner) = rest.trim_start().strip_prefix('(') else {
        return Ok(None);
    };

    let Some(arg_text) = inner.strip_suffix(')') else {
        return Err(LowerError::new("unterminated 'line_indent(' call in message template", span));
    };

    let target = arg_text.trim();

    if target.is_empty() || !target.chars().all(|ch| ch.is_alphanumeric() || ch == '_' || ch == '.') {
        return Err(LowerError::new(
            format!("'line_indent' requires a single capture name, got '{target}'"),
            span,
        ));
    }

    Ok(Some(target.to_string()))
}

fn parse_next_indent_arg(arg_text: &str, span: Span) -> Result<TemplateArg, LowerError> {
    if arg_text.trim().is_empty() {
        return Err(LowerError::new("'next_indent' takes 1 or 2 argument(s), got 0", span));
    }

    let raw_args = split_outside_quotes_on(arg_text, ',');

    if raw_args.len() > 2 {
        return Err(LowerError::new(
            format!("'next_indent' takes 1 or 2 argument(s), got {}", raw_args.len()),
            span,
        ));
    }

    let target = raw_args[0].trim();

    if target.is_empty() || !target.chars().all(|ch| ch.is_alphanumeric() || ch == '_' || ch == '.') {
        return Err(LowerError::new(
            format!("first argument '{target}' to 'next_indent' must be a capture name"),
            span,
        ));
    }

    let fallback = match raw_args.get(1) {
        None => String::new(),
        Some(raw) => match parse_literal(raw.trim(), span)? {
            Value::Str(text) => text,
            _ => {
                return Err(LowerError::new(
                    "second argument to 'next_indent' must be a quoted string",
                    span,
                ));
            }
        },
    };

    Ok(TemplateArg::NextIndent {
        target: target.to_string(),
        fallback,
    })
}

fn parse_literal(raw: &str, span: Span) -> Result<Value, LowerError> {
    if raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"') {
        return Ok(Value::Str(raw[1..raw.len() - 1].to_string()));
    }

    raw.parse::<i64>()
        .map(Value::Int)
        .map_err(|_| LowerError::new(format!("argument '{raw}' must be a quoted string or an integer"), span))
}

fn parse_placeholder_expr(raw: &str, span: Span) -> Result<(String, Vec<TemplateCall>), LowerError> {
    let mut segments = split_outside_quotes(raw).into_iter();
    let mut name = segments.next().unwrap_or_default().trim().to_string();
    let mut calls = Vec::new();
    let mut in_calls = false;

    for segment in segments {
        let trimmed = segment.trim();
        // Treat leading `.ident` segments without `(` as dotted field paths (e.g. `{r.file.path}`).
        if !in_calls && !trimmed.contains('(') {
            name.push('.');
            name.push_str(trimmed);

            continue;
        }

        in_calls = true;
        calls.push(parse_template_call(trimmed, span)?);
    }

    Ok((name, calls))
}

fn parse_template_call(trimmed: &str, span: Span) -> Result<TemplateCall, LowerError> {
    let Some((method_name, rest)) = trimmed.split_once('(') else {
        return Err(LowerError::new(
            format!("invalid method call '.{trimmed}' in message template"),
            span,
        ));
    };

    let Some(arg_text) = rest.strip_suffix(')') else {
        return Err(LowerError::new(
            format!("unterminated method call '.{trimmed}' in message template"),
            span,
        ));
    };

    let Some((method, arity)) = StringMethod::from_name(method_name.trim()) else {
        return Err(LowerError::new(
            format!("unknown string helper '.{}()' in message template", method_name.trim()),
            span,
        ));
    };

    let args = parse_call_args(arg_text, span)?;

    if args.len() != arity {
        return Err(LowerError::new(
            format!(
                "'.{}()' takes {arity} argument(s), got {}",
                method_name.trim(),
                args.len()
            ),
            span,
        ));
    }

    Ok(TemplateCall { method, args })
}
