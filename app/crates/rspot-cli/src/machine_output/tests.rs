// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Public report API coverage, including schema snapshots and string escaping.
use rspot_core::{Diagnostic, Interner, Severity, SourceTable, Span};

use super::{OutputFormat, format_json, format_sarif};

fn reports() -> (Vec<Diagnostic>, SourceTable, Interner) {
    let mut sources = SourceTable::new();
    let source = sources.add("nested/a #é.txt", "é TODO\r\nFIXME");
    let mut interner = Interner::new();
    let findings = [
        (
            "WARN",
            Severity::Warn,
            Span::new(3, 7),
            "é \"quote\"\\path\n\t",
            Some("Because."),
        ),
        ("ERR", Severity::Error, Span::new(3, 14), "Remove both.", None),
        ("INFO", Severity::Info, Span::new(9, 14), "Info.", None),
    ];
    let diagnostics = findings
        .into_iter()
        .map(|(rule, severity, span, message, why)| Diagnostic {
            rule_id: interner.intern(rule),
            severity,
            source,
            span,
            message: message.into(),
            why: why.map(String::from),
        })
        .collect();
    (diagnostics, sources, interner)
}

#[test]
fn parse_supported_formats_returns_selected_mode() {
    // Arrange.
    let values = [None, Some("text"), Some("json"), Some("sarif")];

    // Act.
    let formats = values.map(|value| OutputFormat::parse(value).unwrap());

    // Assert.
    assert_eq!(
        formats,
        [
            OutputFormat::Text,
            OutputFormat::Text,
            OutputFormat::Json,
            OutputFormat::Sarif
        ]
    );
}

#[test]
fn parse_unknown_format_returns_actionable_error() {
    // Arrange.
    let value = Some("xml");

    // Act.
    let error = OutputFormat::parse(value).unwrap_err();

    // Assert.
    assert_eq!(
        error,
        "Invalid value for '--format': 'xml'. Expected 'text', 'json', or 'sarif'."
    );
}

#[test]
fn format_json_findings_matches_schema_snapshot() {
    // Arrange.
    let (diagnostics, sources, interner) = reports();

    // Act.
    let output = format_json(&diagnostics, &sources, &interner);

    // Assert.
    assert_eq!(output, include_str!("../../tests/snapshots/analyze.json").trim_end());
}

#[test]
fn format_json_no_findings_matches_empty_snapshot() {
    // Arrange.
    let (_, sources, interner) = reports();

    // Act.
    let output = format_json(&[], &sources, &interner);

    // Assert.
    assert_eq!(output, include_str!("../../tests/snapshots/clean.json").trim_end());
}

#[test]
fn format_json_control_characters_escapes_entire_control_range() {
    // Arrange.
    let (mut diagnostics, sources, interner) = reports();
    diagnostics[0].message = "\0\u{8}\u{c}\r\u{1b}\u{1f}".into();

    // Act.
    let output = format_json(&diagnostics[..1], &sources, &interner);

    // Assert.
    assert!(output.contains(r#""message": "\u0000\u0008\u000c\r\u001b\u001f""#));
}

#[test]
fn format_sarif_findings_matches_schema_snapshot() {
    // Arrange.
    let (diagnostics, sources, interner) = reports();

    // Act.
    let output = format_sarif(&diagnostics, &sources, &interner);

    // Assert.
    assert_eq!(
        output,
        include_str!("../../tests/snapshots/analyze.sarif.json")
            .replace("{{version}}", rspot_core::version())
            .trim_end()
    );
}

#[test]
fn format_sarif_no_findings_matches_empty_snapshot() {
    // Arrange.
    let (_, sources, interner) = reports();

    // Act.
    let output = format_sarif(&[], &sources, &interner);

    // Assert.
    assert_eq!(
        output,
        include_str!("../../tests/snapshots/clean.sarif.json")
            .replace("{{version}}", rspot_core::version())
            .trim_end()
    );
}
