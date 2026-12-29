// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Source context and caret underlines for terminal diagnostics.
use rspot_ansi::{Color, Style};
use rspot_core::{Diagnostic, Severity, SourceFile, Span};

/// Renders affected source lines, exclusive-span underlines, and an optional explanation.
pub fn format_snippet(diagnostic: &Diagnostic, file: &SourceFile, color: bool) -> String {
    let Some(location) = diagnostic.location else {
        return String::new();
    };

    let text = file.text();
    let (line_start, line_end) = affected_line_bounds(text, location.span);
    let first_line = file.position(location.span.start).line as usize;
    let lines: Vec<_> = text[line_start..line_end].split('\n').collect();
    let window = SnippetWindow {
        lines: &lines,
        offset: line_start,
        first_line,
        target: location.span,
    };

    let mut output = format_snippet_lines(window, diagnostic.severity, color);

    if let Some(why) = &diagnostic.why {
        output.push(Style::new().fg(Color::Cyan).paint(&format!("why: {why}"), color));
    }

    output.join("\n")
}

fn affected_line_bounds(text: &str, span: Span) -> (usize, usize) {
    let start = span.start as usize;
    let end = span.end as usize;
    let line_start = text[..start].rfind('\n').map_or(0, |offset| offset + 1);
    let last = if end > start { end - 1 } else { start };
    // Search bytes because the last included byte can be inside a UTF-8 character.
    let line_end = text.as_bytes()[last..]
        .iter()
        .position(|byte| *byte == b'\n')
        .map_or(text.len(), |offset| last + offset);
    (line_start, line_end)
}

struct SnippetWindow<'a> {
    lines: &'a [&'a str],
    offset: usize,
    first_line: usize,
    target: Span,
}

fn format_snippet_lines(mut window: SnippetWindow<'_>, severity: Severity, color: bool) -> Vec<String> {
    let gutter_width = (window.first_line + window.lines.len() - 1).to_string().len();
    let mut output = Vec::with_capacity(window.lines.len() * 2 + 1);

    for (index, line) in window.lines.iter().enumerate() {
        let content = line.strip_suffix('\r').unwrap_or(line);
        let span = Span::new(
            (window.target.start as usize).saturating_sub(window.offset) as u32,
            (window.target.end as usize).saturating_sub(window.offset) as u32,
        );

        let gutter = format!("{:>gutter_width$} |", window.first_line + index);
        let (preview, padding, width) = underline(content, span);
        let marker = format!("{}{}", " ".repeat(padding), "^".repeat(width.max(1)));

        output.push(format!(
            "{} {preview}",
            Style::new().fg(Color::BrightBlack).paint(&gutter, color)
        ));
        output.push(format!(
            "{} | {}",
            " ".repeat(gutter_width),
            caret_style(severity).paint(&marker, color)
        ));
        window.offset += line.len() + 1;
    }

    output
}

fn underline(line: &str, span: Span) -> (String, usize, usize) {
    let mut preview = String::new();
    let mut column = 0;
    let mut padding = 0;
    let mut width = 0;

    for (offset, ch) in line.char_indices() {
        let rendered = match ch {
            '\t' => " ".repeat(4 - column % 4),
            ch if ch.is_control() => ch.escape_default().to_string(),
            ch => ch.to_string(),
        };

        let length = rendered.chars().count();

        if offset < span.start as usize {
            padding += length;
        } else if offset < span.end as usize {
            width += length;
        }

        column += length;
        preview.push_str(&rendered);
    }

    (preview, padding, width)
}

fn caret_style(severity: Severity) -> Style {
    let color = match severity {
        Severity::Error => Color::Red,
        Severity::Warn => Color::Yellow,
        Severity::Info => Color::Cyan,
    };

    Style::new().bold().fg(color)
}

#[cfg(test)]
mod tests {
    use rspot_core::{Diagnostic, Severity, SourceTable, Span, Symbol};

    use super::format_snippet;

    fn fixture(text: &str, span: Span) -> (SourceTable, Diagnostic) {
        let mut sources = SourceTable::new();
        let source = sources.add("a.txt", text);
        let diagnostic = Diagnostic {
            rule_id: Symbol(0),
            severity: Severity::Error,
            location: Some(rspot_core::DiagnosticLocation { source, span }),
            message: "Remove TODO.".into(),
            why: None,
            fix: None,
        };

        (sources, diagnostic)
    }

    #[test]
    fn format_snippet_partial_line_underlines_only_match() {
        // Arrange.
        let (sources, diagnostic) = fixture("ok\n  TODO later\nend", Span::new(5, 9));

        // Act.
        let output = format_snippet(&diagnostic, sources.get(diagnostic.location.unwrap().source), false);

        // Assert.
        assert_eq!(output, "2 |   TODO later\n  |   ^^^^");
    }

    #[test]
    fn format_snippet_multiline_span_underlines_each_affected_line() {
        // Arrange.
        let (sources, diagnostic) = fixture("ignored\na b\nc d\nignored", Span::new(10, 13));

        // Act.
        let output = format_snippet(&diagnostic, sources.get(diagnostic.location.unwrap().source), false);

        // Assert.
        assert_eq!(output, "2 | a b\n  |   ^\n3 | c d\n  | ^");
    }

    #[test]
    fn format_snippet_exclusive_end_excludes_next_line() {
        // Arrange.
        let (sources, diagnostic) = fixture("TODO\nend", Span::new(0, 5));

        // Act.
        let output = format_snippet(&diagnostic, sources.get(diagnostic.location.unwrap().source), false);

        // Assert.
        assert_eq!(output, "1 | TODO\n  | ^^^^");
    }

    #[test]
    fn format_snippet_crlf_omits_carriage_return() {
        // Arrange.
        let (sources, diagnostic) = fixture("ok\r\nTODO\r\n", Span::new(4, 8));

        // Act.
        let output = format_snippet(&diagnostic, sources.get(diagnostic.location.unwrap().source), false);

        // Assert.
        assert_eq!(output, "2 | TODO\n  | ^^^^");
    }

    #[test]
    fn format_snippet_unicode_uses_character_offsets() {
        // Arrange.
        let (sources, diagnostic) = fixture("é café", Span::new(3, 8));

        // Act.
        let output = format_snippet(&diagnostic, sources.get(diagnostic.location.unwrap().source), false);

        // Assert.
        assert_eq!(output, "1 | é café\n  |   ^^^^");
    }

    #[test]
    fn format_snippet_tabs_align_with_four_column_stops() {
        // Arrange.
        let (sources, diagnostic) = fixture("a\tTODO\t", Span::new(2, 7));

        // Act.
        let output = format_snippet(&diagnostic, sources.get(diagnostic.location.unwrap().source), false);

        // Assert.
        assert_eq!(output, "1 | a   TODO    \n  |     ^^^^^^^^");
    }

    #[test]
    fn format_snippet_empty_file_marks_insertion_point() {
        // Arrange.
        let (sources, diagnostic) = fixture("", Span::new(0, 0));

        // Act.
        let output = format_snippet(&diagnostic, sources.get(diagnostic.location.unwrap().source), false);

        // Assert.
        assert_eq!(output, "1 | \n  | ^");
    }

    #[test]
    fn format_snippet_empty_span_at_eof_marks_final_column() {
        // Arrange.
        let (sources, diagnostic) = fixture("ok", Span::new(2, 2));

        // Act.
        let output = format_snippet(&diagnostic, sources.get(diagnostic.location.unwrap().source), false);

        // Assert.
        assert_eq!(output, "1 | ok\n  |   ^");
    }

    #[test]
    fn format_snippet_trailing_newline_eof_marks_empty_line() {
        // Arrange.
        let (sources, diagnostic) = fixture("ok\n", Span::new(3, 3));

        // Act.
        let output = format_snippet(&diagnostic, sources.get(diagnostic.location.unwrap().source), false);

        // Assert.
        assert_eq!(output, "2 | \n  | ^");
    }

    #[test]
    fn format_snippet_line_number_transition_aligns_gutters() {
        // Arrange.
        let (sources, diagnostic) = fixture("\n\n\n\n\n\n\n\na\nb", Span::new(8, 11));

        // Act.
        let output = format_snippet(&diagnostic, sources.get(diagnostic.location.unwrap().source), false);

        // Assert.
        assert_eq!(output, " 9 | a\n   | ^\n10 | b\n   | ^");
    }

    #[test]
    fn format_snippet_explanation_without_color_emits_plain_text() {
        // Arrange.
        let (sources, mut diagnostic) = fixture("TODO", Span::new(0, 4));

        diagnostic.why = Some("Finish the work.".into());

        // Act.
        let output = format_snippet(&diagnostic, sources.get(diagnostic.location.unwrap().source), false);

        // Assert.
        assert_eq!(output, "1 | TODO\n  | ^^^^\nwhy: Finish the work.");
    }

    #[test]
    fn format_snippet_color_enabled_styles_each_severity() {
        // Arrange.
        let (sources, mut diagnostic) = fixture("x", Span::new(0, 1));

        diagnostic.why = Some("Explain.".into());
        let cases = [(Severity::Error, 31), (Severity::Warn, 33), (Severity::Info, 36)];

        for (severity, code) in cases {
            diagnostic.severity = severity;

            // Act.
            let output = format_snippet(&diagnostic, sources.get(diagnostic.location.unwrap().source), true);

            // Assert.
            assert_eq!(
                output,
                format!("\x1b[90m1 |\x1b[0m x\n  | \x1b[1;{code}m^\x1b[0m\n\x1b[36mwhy: Explain.\x1b[0m")
            );
        }
    }
}
