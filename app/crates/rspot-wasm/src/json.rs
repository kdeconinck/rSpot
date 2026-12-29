// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Minimal JSON output builder for browser responses; no input JSON parser is needed.
use std::fmt::Write;

use rspot_core::{Span, Value};

pub(crate) fn string(text: &str) -> String {
    let mut output = String::from("\"");
    for ch in text.chars() {
        match ch {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\u{0}'..='\u{1f}' => write!(output, "\\u{:04x}", ch as u32).unwrap(),
            _ => output.push(ch),
        }
    }
    output.push('"');
    output
}

pub(crate) fn array(items: impl IntoIterator<Item = String>) -> String {
    format!("[{}]", items.into_iter().collect::<Vec<_>>().join(","))
}

pub(crate) fn object<const N: usize>(fields: [(&str, String); N]) -> String {
    map(fields.into_iter().map(|(key, value)| (key.to_string(), value)))
}

pub(crate) fn map(fields: impl IntoIterator<Item = (String, String)>) -> String {
    let fields = fields
        .into_iter()
        .map(|(key, value)| format!("{}:{value}", string(&key)));
    format!("{{{}}}", fields.collect::<Vec<_>>().join(","))
}

pub(crate) fn span(span: Span) -> String {
    object([("start", span.start.to_string()), ("end", span.end.to_string())])
}

pub(crate) fn value(value: &Value) -> String {
    match value {
        Value::Str(text) | Value::IntText(text) => string(text),
        Value::Int(number) => number.to_string(),
        Value::Bool(boolean) => boolean.to_string(),
    }
}
