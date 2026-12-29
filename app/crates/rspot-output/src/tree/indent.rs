// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Indented-block formatter for grouped terminal output.

/// Renders a `header` followed by `lines` indented by `indent_spaces` spaces.
pub fn render_indented(header: &str, lines: &[&str], indent_spaces: usize) -> String {
    let indent = " ".repeat(indent_spaces);
    let mut output = header.to_string();

    for line in lines {
        output.push('\n');
        output.push_str(&indent);
        output.push_str(line);
    }

    output
}

#[cfg(test)]
mod tests {
    use super::render_indented;

    #[test]
    fn render_indented_empty_lines_returns_header_only() {
        // Arrange.
        let header = "Summary";

        // Act.
        let output = render_indented(header, &[], 2);

        // Assert.
        assert_eq!(output, "Summary");
    }

    #[test]
    fn render_indented_multiple_lines_indents_each_line() {
        // Arrange.
        let lines = ["first", "second"];

        // Act.
        let output = render_indented("Header", &lines, 2);

        // Assert.
        assert_eq!(output, "Header\n  first\n  second");
    }
}
