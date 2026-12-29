// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Compiled message and `why` templates supporting `{name}` interpolation and `{{`/`}}` escapes.
use std::collections::{BTreeMap, BTreeSet};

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
                '{' if chars.peek() == Some(&'{') => {
                    let _ = chars.next();
                    literal.push('{');
                }
                '}' if chars.peek() == Some(&'}') => {
                    let _ = chars.next();
                    literal.push('}');
                }
                '}' => {
                    return Err(LowerError::new(
                        "unmatched '}' in message template; escape with '}}'",
                        span,
                    ));
                }
                '{' => {
                    flush_literal(&mut parts, &mut literal);
                    let expr_text = read_placeholder(&mut chars, span)?;
                    let trimmed = expr_text.trim();

                    if allowed.contains(trimmed) {
                        parts.push(TemplatePart::Placeholder {
                            name: trimmed.to_string(),
                            calls: Vec::new(),
                        });
                        continue;
                    }

                    let (name, calls) = parse_placeholder_expr(&expr_text, span)?;

                    if !allowed.contains(&name) {
                        return Err(LowerError::new(
                            format!("unknown placeholder '{{{name}}}' in message template"),
                            span,
                        ));
                    }

                    parts.push(TemplatePart::Placeholder { name, calls });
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
            match part {
                TemplatePart::Literal(text) => output.push_str(text),
                TemplatePart::Placeholder { name, calls } => {
                    let Some(initial) = values.get(name) else {
                        continue;
                    };

                    let mut current = initial.clone();

                    for call in calls {
                        let (Value::Str(ref text) | Value::IntText(ref text)) = current else {
                            break;
                        };

                        match apply_string_method(call.method, text, &call.args) {
                            Ok(next) => current = next,
                            Err(_) => break,
                        }
                    }

                    match current {
                        Value::Str(text) | Value::IntText(text) => output.push_str(&text),
                        Value::Int(num) => output.push_str(&num.to_string()),
                        Value::Bool(flag) => output.push_str(&flag.to_string()),
                    }
                }
            }
        }

        output
    }

    /// Renders this template by substituting `{name}` placeholders from pre-evaluated `values`,
    /// failing on unbound placeholders or invalid method calls.
    pub fn try_render_values(&self, values: &BTreeMap<String, Value>) -> Result<String, String> {
        let mut output = String::new();

        for part in &self.parts {
            match part {
                TemplatePart::Literal(text) => output.push_str(text),
                TemplatePart::Placeholder { name, calls } => {
                    let Some(initial) = values.get(name) else {
                        return Err(format!("unbound placeholder '{{{name}}}' in format template"));
                    };

                    let mut current = initial.clone();

                    for call in calls {
                        let (Value::Str(ref text) | Value::IntText(ref text)) = current else {
                            return Err(format!("string method receiver must be a string, got '{current:?}'"));
                        };

                        current = apply_string_method(call.method, text, &call.args)?;
                    }

                    match current {
                        Value::Str(text) | Value::IntText(text) => output.push_str(&text),
                        Value::Int(num) => output.push_str(&num.to_string()),
                        Value::Bool(flag) => output.push_str(&flag.to_string()),
                    }
                }
            }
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
            match part {
                TemplatePart::Literal(text) => output.push_str(text),
                TemplatePart::Placeholder { name, calls } => {
                    output.push('{');
                    output.push_str(name);
                    for call in calls {
                        output.push('.');
                        output.push_str(call.method.name());
                        output.push('(');
                        for (idx, arg) in call.args.iter().enumerate() {
                            if idx > 0 {
                                output.push_str(", ");
                            }
                            match arg {
                                Value::Str(text) => {
                                    output.push('"');
                                    output.push_str(text);
                                    output.push('"');
                                }
                                Value::IntText(text) => output.push_str(text),
                                Value::Int(num) => output.push_str(&num.to_string()),
                                Value::Bool(flag) => output.push_str(&flag.to_string()),
                            }
                        }
                        output.push(')');
                    }
                    output.push('}');
                }
            }
        }

        output
    }
}

/// Extracts placeholder binding names from a raw template string (best-effort for dependency detection).
pub(crate) fn extract_placeholder_names(raw: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut chars = raw.chars().peekable();
    let dummy = Span::new(0, 0);

    while let Some(ch) = chars.next() {
        match ch {
            '{' if chars.peek() == Some(&'{') => {
                let _ = chars.next();
            }
            '}' if chars.peek() == Some(&'}') => {
                let _ = chars.next();
            }
            '{' => {
                if let Ok(expr_text) = read_placeholder(&mut chars, dummy)
                    && let Ok((name, _)) = parse_placeholder_expr(&expr_text, dummy)
                {
                    names.insert(name);
                }
            }
            _ => {}
        }
    }

    names
}

fn flush_literal(parts: &mut Vec<TemplatePart>, literal: &mut String) {
    if !literal.is_empty() {
        parts.push(TemplatePart::Literal(std::mem::take(literal)));
    }
}

fn read_placeholder(chars: &mut std::iter::Peekable<std::str::Chars<'_>>, span: Span) -> Result<String, LowerError> {
    let mut name = String::new();

    for ch in chars.by_ref() {
        if ch == '}' {
            if name.is_empty() {
                return Err(LowerError::new("empty placeholder '{}' in message template", span));
            }

            return Ok(name);
        }

        name.push(ch);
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
        match ch {
            '"' => quoted = !quoted,
            '(' if !quoted => paren_depth += 1,
            ')' if !quoted => paren_depth = paren_depth.saturating_sub(1),
            '.' if !quoted && paren_depth == 0 => {
                parts.push(&raw[start..idx]);
                start = idx + 1;
            }
            _ => {}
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
        match ch {
            '"' => quoted = !quoted,
            ch if ch == separator && !quoted => {
                parts.push(&raw[start..idx]);
                start = idx + 1;
            }
            _ => {}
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

        calls.push(TemplateCall { method, args });
    }

    Ok((name, calls))
}
