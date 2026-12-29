// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Compiled message and `why` templates supporting `{name}` interpolation and `{{`/`}}` escapes.
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use super::{LowerError, Value, apply_string_method};
use crate::{Span, StringMethod};

/// Single chained string helper call inside a template placeholder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateCall {
    /// Helper method invoked on the current string value.
    pub method: StringMethod,

    /// Literal arguments (quoted strings or integers), in call order.
    pub args: Vec<Value>,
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

        self.render_values(&values)
    }

    /// Renders this template by substituting `{name}` placeholders from pre-evaluated `values`.
    pub fn render_values(&self, values: &BTreeMap<String, Value>) -> String {
        let mut output = String::new();

        for part in &self.parts {
            render_part_lenient(part, values, &mut output);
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

    Ok(TemplatePart::Placeholder { name, calls })
}

fn render_part_lenient(part: &TemplatePart, values: &BTreeMap<String, Value>, output: &mut String) {
    let TemplatePart::Placeholder { name, calls } = part else {
        if let TemplatePart::Literal(text) = part {
            output.push_str(text);
        }

        return;
    };

    let Some(initial) = values.get(name) else {
        return;
    };

    let current = apply_calls_lenient(initial.clone(), calls);

    push_value(current, output);
}

fn apply_calls_lenient(mut current: Value, calls: &[TemplateCall]) -> Value {
    for call in calls {
        let (Value::Str(ref text) | Value::IntText(ref text)) = current else {
            break;
        };

        let Ok(next) = apply_string_method(call.method, text, &call.args) else {
            break;
        };

        current = next;
    }

    current
}

fn render_part_strict(
    part: &TemplatePart,
    values: &BTreeMap<String, Value>,
    output: &mut String,
) -> Result<(), String> {
    let TemplatePart::Placeholder { name, calls } = part else {
        if let TemplatePart::Literal(text) = part {
            output.push_str(text);
        }

        return Ok(());
    };

    let Some(initial) = values.get(name) else {
        return Err(format!("unbound placeholder '{{{name}}}' in format template"));
    };

    let current = apply_calls_strict(initial.clone(), calls)?;

    push_value(current, output);

    Ok(())
}

fn apply_calls_strict(mut current: Value, calls: &[TemplateCall]) -> Result<Value, String> {
    for call in calls {
        let (Value::Str(ref text) | Value::IntText(ref text)) = current else {
            return Err(format!("string method receiver must be a string, got '{current:?}'"));
        };

        current = apply_string_method(call.method, text, &call.args)?;
    }

    Ok(current)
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

fn push_arg_display(arg: &Value, output: &mut String) {
    match arg {
        Value::Str(text) => {
            output.push('"');
            output.push_str(text);
            output.push('"');
        }
        Value::IntText(text) => output.push_str(text),
        Value::Int(num) => write!(output, "{num}").expect("writing to String cannot fail"),
        Value::Bool(flag) => output.push_str(if *flag { "true" } else { "false" }),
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

    for (idx, ch) in raw.char_indices() {
        if ch == '"' {
            quoted = !quoted;

            continue;
        }

        if ch == separator && !quoted {
            parts.push(&raw[start..idx]);
            start = idx + 1;
        }
    }

    parts.push(&raw[start..]);

    parts
}

/// Parses comma-separated literal arguments: double-quoted strings or integers.
fn parse_call_args(text: &str, span: Span) -> Result<Vec<Value>, LowerError> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }

    split_outside_quotes_on(text, ',')
        .into_iter()
        .map(|raw| parse_literal(raw.trim(), span))
        .collect()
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
