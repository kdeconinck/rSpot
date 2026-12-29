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
    let mut output = String::from("{\n");

    for (index, (key, value)) in fields.iter().enumerate() {
        if index > 0 {
            output.push_str(",\n");
        }

        output.push_str("  ");
        output.push_str(&string(key));
        output.push_str(": ");
        write_indented(&mut output, value);
    }

    output.push_str("\n}");

    output
}

/// Renders already serialized array elements.
pub(crate) fn array(values: impl Iterator<Item = String>) -> String {
    let mut output = String::new();

    for (index, value) in values.enumerate() {
        if index == 0 {
            output.push_str("[\n  ");
        } else {
            output.push_str(",\n  ");
        }
        write_indented(&mut output, &value);
    }

    if output.is_empty() {
        return "[]".into();
    }

    output.push_str("\n]");

    output
}

fn write_indented(output: &mut String, value: &str) {
    for (index, line) in value.split('\n').enumerate() {
        if index > 0 {
            output.push_str("\n  ");
        }

        output.push_str(line);
    }
}
