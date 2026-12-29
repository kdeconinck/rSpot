// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Shared display formatters for token inspection CLI commands.
use rspot_core::TokenPattern;

/// Formats a [`TokenPattern`] as a concise label for terminal inspection tables and trees.
pub fn format_pattern(pattern: &TokenPattern) -> String {
    match pattern {
        TokenPattern::Literal(lit) => format!("token(\"{}\")", escape_preview(lit)),
        TokenPattern::Ident => "ident".to_string(),
        TokenPattern::Int => "int".to_string(),
        TokenPattern::Str => "str".to_string(),
        TokenPattern::DocComment => "doc_comment".to_string(),
        TokenPattern::Newline => "newline".to_string(),
        TokenPattern::Parens => "parens".to_string(),
        TokenPattern::Braces => "braces".to_string(),
        TokenPattern::Brackets => "brackets".to_string(),
        TokenPattern::Custom(_) => "custom".to_string(),
    }
}

/// Escapes control whitespace so source previews stay on a single terminal line.
pub fn escape_preview(text: &str) -> String {
    let mut out = String::with_capacity(text.len());

    for ch in text.chars() {
        match ch {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }

    out
}
