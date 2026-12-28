// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Triple-quoted multiline string dedenting helper.

/// Strips outer `"""` delimiters, edge blank lines, and common leading indentation.
pub(crate) fn dedent_triple_string(raw: &str) -> String {
    let mut inner = &raw[3..raw.len() - 3];

    if let Some(rest) = inner.strip_prefix("\r\n") {
        inner = rest;
    } else if let Some(rest) = inner.strip_prefix('\n') {
        inner = rest;
    }

    if let Some(last_newline) = inner.rfind('\n') {
        let trailing = &inner[last_newline + 1..];

        if trailing.chars().all(|ch| ch == ' ' || ch == '\t') {
            inner = inner[..last_newline]
                .strip_suffix('\r')
                .unwrap_or(&inner[..last_newline]);
        }
    }

    let min_indent = inner
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(leading_indent)
        .min()
        .unwrap_or(0);

    inner
        .split('\n')
        .map(|line| strip_indent(line, min_indent))
        .collect::<Vec<&str>>()
        .join("\n")
}

fn leading_indent(line: &str) -> usize {
    line.bytes().take_while(|&byte| byte == b' ' || byte == b'\t').count()
}

fn strip_indent(line: &str, count: usize) -> &str {
    let strip = leading_indent(line).min(count);

    &line[strip..]
}

#[cfg(test)]
mod tests {
    use super::dedent_triple_string;

    #[test]
    fn dedent_triple_string_strips_common_indent_and_edge_newlines() {
        // Arrange.
        let raw = "\"\"\"\n  ok\n    TODO\n\"\"\"";

        // Act.
        let text = dedent_triple_string(raw);

        // Assert.
        assert_eq!(text, "ok\n  TODO");
    }

    #[test]
    fn dedent_triple_string_single_line_keeps_text() {
        // Arrange.
        let raw = "\"\"\"TODO\"\"\"";

        // Act.
        let text = dedent_triple_string(raw);

        // Assert.
        assert_eq!(text, "TODO");
    }
}
