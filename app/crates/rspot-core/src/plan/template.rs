// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Compiled message and `why` templates supporting `{name}` interpolation and `{{`/`}}` escapes.
use std::collections::{BTreeMap, BTreeSet};

use super::LowerError;
use crate::Span;

/// Single segment of a compiled [`MessageTemplate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemplatePart {
    /// Literal text emitted verbatim (including `[...]` and unescaped braces).
    Literal(String),

    /// Capture placeholder `{name}` substituted with matched source text.
    Placeholder(String),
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
                    let name = read_placeholder(&mut chars, span)?;

                    if !allowed.contains(&name) {
                        return Err(LowerError::new(
                            format!("unknown placeholder '{{{name}}}' in message template"),
                            span,
                        ));
                    }

                    parts.push(TemplatePart::Placeholder(name));
                }
                other => literal.push(other),
            }
        }

        flush_literal(&mut parts, &mut literal);

        Ok(Self { parts })
    }

    /// Renders this template by substituting `{name}` placeholders from `captures` in `source`.
    pub fn render(&self, captures: &BTreeMap<String, Span>, source: &str) -> String {
        let mut output = String::new();

        for part in &self.parts {
            match part {
                TemplatePart::Literal(text) => output.push_str(text),
                TemplatePart::Placeholder(name) => {
                    if let Some(span) = captures.get(name) {
                        output.push_str(span.slice(source));
                    }
                }
            }
        }

        output
    }

    /// Returns the compiled template segments.
    pub fn parts(&self) -> &[TemplatePart] {
        &self.parts
    }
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
