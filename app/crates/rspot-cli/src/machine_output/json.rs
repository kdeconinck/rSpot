// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Minimal JSON serialization for report values, with complete string escaping.
use std::fmt::Write;

/// Quotes a string and escapes JSON control characters.
pub(crate) fn string(value: &str) -> String {
    let mut output = String::from("\"");
    for ch in value.chars() {
        match ch {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            '\u{00}'..='\u{1f}' => write!(output, "\\u{:04x}", ch as u32).unwrap(),
            _ => output.push(ch),
        }
    }
    output.push('"');
    output
}

/// Renders named fields whose values are already serialized.
pub(crate) fn object(fields: &[(&str, String)]) -> String {
    let fields = fields
        .iter()
        .map(|(key, value)| format!("  {}: {}", string(key), value.replace('\n', "\n  ")));
    format!("{{\n{}\n}}", fields.collect::<Vec<_>>().join(",\n"))
}

/// Renders already serialized array elements.
pub(crate) fn array(values: impl Iterator<Item = String>) -> String {
    let values = values.collect::<Vec<_>>();
    if values.is_empty() {
        return "[]".into();
    }
    let body = values.join(",\n").replace('\n', "\n  ");
    format!("[\n  {body}\n]")
}
