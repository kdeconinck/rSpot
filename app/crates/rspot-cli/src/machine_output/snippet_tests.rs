// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Source embedding behavior through the public SARIF and HTML reporting APIs.
use rspot_core::{Diagnostic, Interner, Severity, SourceTable, Span};

use super::{ReportOptions, format_html, format_sarif};

fn fixture(text: &str, span: Span) -> (Vec<Diagnostic>, SourceTable, Interner) {
    let mut sources = SourceTable::new();
    let source = sources.add("notes.txt", text);
    let mut interner = Interner::new();
    let diagnostics = vec![Diagnostic {
        rule_id: interner.intern("RULE"),
        severity: Severity::Error,
        location: Some(rspot_core::DiagnosticLocation { source, span }),
        message: "Resolve this.".into(),
        why: None,
        fix: None,
    }];
    (diagnostics, sources, interner)
}

fn sarif(text: &str, span: Span) -> String {
    let (diagnostics, sources, interner) = fixture(text, span);

    format_sarif(
        &diagnostics,
        &sources,
        &interner,
        ReportOptions {
            show_snippets: true,
            ..Default::default()
        },
    )
}

#[test]
fn format_sarif_snippets_enabled_embeds_exact_match_and_source_context() {
    // Arrange.
    let text = "é TODO\r\nFIXME";
    // Act.
    let report = sarif(text, Span::new(3, 7));
    // Assert.
    assert!(report.contains(r#""text": "TODO""#) && report.contains(r#""text": "é TODO\r\nFIXME""#));
}

#[test]
fn format_sarif_middle_match_limits_context_to_adjacent_lines() {
    // Arrange.
    let text = "first\nbefore\nTODO\nafter\nlast";
    let start = text.find("TODO").unwrap() as u32;
    // Act.
    let report = sarif(text, Span::new(start, start + 4));
    // Assert.
    assert!(
        report.contains(r#""text": "before\nTODO\nafter\n""#)
            && report.contains(r#""startLine": 2"#)
            && report.contains(r#""endLine": 5"#)
    );
}

#[test]
fn format_sarif_match_ending_at_next_line_keeps_one_following_line() {
    // Arrange.
    let text = "one\nTODO\nnext\nafter";
    // Act.
    let report = sarif(text, Span::new(4, 9));
    // Assert.
    assert!(report.contains(r#""text": "one\nTODO\nnext\n""#));
}

#[test]
fn format_sarif_entire_file_match_omits_redundant_context_region() {
    // Arrange.
    let text = "TODO";
    // Act.
    let report = sarif(text, Span::new(0, 4));
    // Assert.
    assert!(report.contains(r#""text": "TODO""#) && !report.contains("contextRegion"));
}

#[test]
fn format_sarif_multibyte_match_at_eof_preserves_unicode_source() {
    // Arrange.
    let text = "before\né";
    // Act.
    let report = sarif(text, Span::new(7, 9));
    // Assert.
    assert!(report.contains(r#""text": "é""#) && report.contains(r#""endColumn": 2"#));
}

#[test]
fn format_sarif_empty_match_at_eof_embeds_insertion_context() {
    // Arrange.
    let text = "one\n";
    // Act.
    let report = sarif(text, Span::new(4, 4));
    // Assert.
    assert!(report.contains(r#""text": """#) && report.contains(r#""text": "one\n""#));
}

#[test]
fn format_html_snippets_enabled_escapes_embedded_source_markup() {
    // Arrange.
    let text = "</script><img src=x onerror=alert(1)>";
    let (diagnostics, sources, interner) = fixture(text, Span::new(0, text.len() as u32));
    // Act.
    let report = format_html(
        &diagnostics,
        &sources,
        &interner,
        ReportOptions {
            show_snippets: true,
            ..Default::default()
        },
    );
    // Assert.
    assert!(report.contains(r"\u003c/script\u003e\u003cimg") && !report.contains("<img src=x"));
}
