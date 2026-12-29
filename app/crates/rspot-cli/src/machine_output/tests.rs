// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Public report API coverage, including schema snapshots and string escaping.
use std::collections::BTreeMap;

use rspot_core::{Diagnostic, Interner, Severity, SourceTable, Span, Symbol};

use super::{OutputFormat, ReportOptions, format_github, format_html, format_json, format_sarif};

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
            location: Some(rspot_core::DiagnosticLocation { source, span }),
            message: message.into(),
            why: why.map(String::from),
            fix: None,
        })
        .collect();
    (diagnostics, sources, interner)
}

#[test]
fn parse_supported_formats_returns_selected_mode() {
    // Arrange.
    let values = [
        None,
        Some("text"),
        Some("json"),
        Some("sarif"),
        Some("html"),
        Some("github"),
    ];

    // Act.
    let formats = values.map(|value| OutputFormat::parse(value).unwrap());

    // Assert.
    assert_eq!(
        formats,
        [
            OutputFormat::Text,
            OutputFormat::Text,
            OutputFormat::Json,
            OutputFormat::Sarif,
            OutputFormat::Html,
            OutputFormat::Github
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
        "Invalid value for '--format': 'xml'. Expected 'text', 'json', 'sarif', 'html', or 'github'."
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
    let output = format_sarif(&diagnostics, &sources, &interner, ReportOptions::default());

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
    let output = format_sarif(&[], &sources, &interner, ReportOptions::default());

    // Assert.
    assert_eq!(
        output,
        include_str!("../../tests/snapshots/clean.sarif.json")
            .replace("{{version}}", rspot_core::version())
            .trim_end()
    );
}

#[test]
fn format_sarif_rule_tags_emits_driver_rules_sorted_by_id() {
    // Arrange.
    let (diagnostics, sources, interner) = reports();
    let rule_tags = BTreeMap::from([
        (diagnostics[0].rule_id, vec!["style".into(), "ci".into()]),
        (diagnostics[1].rule_id, vec!["security".into()]),
    ]);
    let options = ReportOptions {
        show_snippets: false,
        rule_tags: Some(&rule_tags),
        ..Default::default()
    };

    // Act.
    let output = format_sarif(&diagnostics, &sources, &interner, options);

    // Assert.
    let err_pos = output.find(r#""id": "ERR""#).unwrap();
    let warn_pos = output.find(r#""id": "WARN""#).unwrap();

    assert!(
        err_pos < warn_pos
            && output.contains(concat!(
                "          \"rules\": [\n",
                "            {\n",
                "              \"id\": \"ERR\",\n",
                "              \"properties\": {\n",
                "                \"tags\": [\n",
                "                  \"security\"\n",
                "                ]\n",
                "              }\n",
                "            },\n",
                "            {\n",
                "              \"id\": \"WARN\",\n",
                "              \"properties\": {\n",
                "                \"tags\": [\n",
                "                  \"style\",\n",
                "                  \"ci\"\n",
                "                ]\n",
                "              }\n",
                "            }\n",
                "          ]"
            ))
            && !output.contains(r#""id": "INFO""#)
    );
}

#[test]
fn format_sarif_rule_tags_excludes_unreported_rules() {
    // Arrange.
    let (diagnostics, sources, mut interner) = reports();
    let unused: Symbol = interner.intern("UNUSED");
    let rule_tags = BTreeMap::from([(unused, vec!["security".into()])]);
    let options = ReportOptions {
        show_snippets: false,
        rule_tags: Some(&rule_tags),
        ..Default::default()
    };

    // Act.
    let output = format_sarif(&diagnostics[..1], &sources, &interner, options);

    // Assert.
    assert!(!output.contains(r#""rules""#) && !output.contains("UNUSED"));
}

#[test]
fn format_html_findings_embeds_report_and_offline_assets() {
    // Arrange.
    let (diagnostics, sources, interner) = reports();

    // Act.
    let output = format_html(&diagnostics, &sources, &interner, ReportOptions::default());

    // Assert.
    assert!(
        output.contains("<!doctype html>")
            && output.contains("Import SARIF")
            && output.contains(r#"<link rel="icon" type="image/svg+xml" href="data:image/svg+xml,%3C"#)
            && output.contains(&format_sarif(
                &diagnostics,
                &sources,
                &interner,
                ReportOptions::default()
            ))
            && !output.contains("{{style}}")
            && !output.contains("<script src=")
            && !output.contains("<link rel=\"stylesheet\"")
    );
}

#[test]
fn format_html_hostile_message_escapes_script_delimiters() {
    // Arrange.
    let (mut diagnostics, sources, interner) = reports();

    diagnostics[0].message = "</script><img src=x onerror=alert(1)> & {{style}}".into();

    // Act.
    let output = format_html(&diagnostics[..1], &sources, &interner, ReportOptions::default());

    // Assert.
    assert!(
        output.contains(r"\u003c/script\u003e\u003cimg src=x onerror=alert(1)\u003e \u0026 {{style}}")
            && !output.contains("<img src=x")
    );
}

#[test]
fn format_html_no_findings_embeds_empty_results() {
    // Arrange.
    let (_, sources, interner) = reports();

    // Act.
    let output = format_html(&[], &sources, &interner, ReportOptions::default());

    // Assert.
    assert!(output.contains(&format_sarif(&[], &sources, &interner, ReportOptions::default())));
}

#[test]
fn format_html_rule_tags_escapes_hostile_tag_names() {
    // Arrange.
    let (diagnostics, sources, interner) = reports();
    let rule_tags = BTreeMap::from([(
        diagnostics[0].rule_id,
        vec!["</script><img src=x onerror=alert(1)>".into()],
    )]);
    let options = ReportOptions {
        show_snippets: false,
        rule_tags: Some(&rule_tags),
        ..Default::default()
    };

    // Act.
    let output = format_html(&diagnostics[..1], &sources, &interner, options);

    // Assert.
    assert!(
        output.contains(r"\u003c/script\u003e\u003cimg src=x onerror=alert(1)\u003e") && !output.contains("<img src=x")
    );
}

#[test]
fn format_html_playground_bundles_escapes_script_delimiters_and_placeholders() {
    // Arrange.
    let (diagnostics, sources, interner) = reports();
    let hostile = r#"{"rules":{},"blobs":["</script>{{data}}{{bundles}}&"]}"#;
    let options = ReportOptions {
        playground_bundles: Some(hostile),
        ..Default::default()
    };

    // Act.
    let output = format_html(&diagnostics[..1], &sources, &interner, options);

    // Assert.
    assert!(output.contains(r"\u003c/script\u003e{{data}}{{bundles}}\u0026") && !output.contains("</script>{{data}}"));
}

#[test]
fn format_github_findings_renders_annotations_in_diagnostic_order() {
    // Arrange.
    let (diagnostics, sources, interner) = reports();

    // Act.
    let output = format_github(&diagnostics, &sources, &interner, None);

    // Assert.
    assert_eq!(
        output,
        concat!(
            "::warning file=nested/a #é.txt,line=1,endLine=1,title=WARN::é \"quote\"\\path%0A\t%0ABecause.\n",
            "::error file=nested/a #é.txt,line=1,endLine=2,title=ERR::Remove both.\n",
            "::notice file=nested/a #é.txt,line=2,endLine=2,title=INFO::Info."
        )
    );
}

#[test]
fn format_github_no_findings_returns_empty_string() {
    // Arrange.
    let (_, sources, interner) = reports();

    // Act.
    let output = format_github(&[], &sources, &interner, None);

    // Assert.
    assert_eq!(output, "");
}

#[test]
fn format_github_special_characters_escapes_text_per_toolkit_rules() {
    // Arrange.
    let (mut diagnostics, sources, interner) = reports();

    diagnostics[0].message = "100% bad: a,b\r\n%0A".into();
    diagnostics[0].why = Some("50%\r\nnext: one,two".into());

    // Act.
    let output = format_github(&diagnostics[..1], &sources, &interner, None);

    // Assert.
    assert_eq!(
        output,
        concat!(
            "::warning file=nested/a #é.txt,line=1,endLine=1,title=WARN::",
            "100%25 bad: a,b%0D%0A%250A%0A50%25%0D%0Anext: one,two"
        )
    );
}

#[test]
fn format_github_special_characters_escapes_property_delimiters() {
    // Arrange.
    let mut sources = SourceTable::new();
    let source = sources.add("dir/a:b,c%1\r\n.txt", "TODO");
    let mut interner = Interner::new();
    let diagnostics = [Diagnostic {
        rule_id: interner.intern("R:1,2%3\r\n"),
        severity: Severity::Error,
        location: Some(rspot_core::DiagnosticLocation {
            source,
            span: Span::new(0, 4),
        }),
        message: "msg".into(),
        why: None,
        fix: None,
    }];

    // Act.
    let output = format_github(&diagnostics, &sources, &interner, Some("sub:dir,1%2"));

    // Assert.
    assert_eq!(
        output,
        "::error file=sub%3Adir%2C1%252/dir/a%3Ab%2Cc%251%0D%0A.txt,line=1,endLine=1,title=R%3A1%2C2%253%0D%0A::msg"
    );
}

#[test]
fn format_github_path_prefix_normalizes_separators() {
    // Arrange.
    let mut sources = SourceTable::new();
    let source = sources.add("sub\\a.cs", "TODO");
    let mut interner = Interner::new();
    let diagnostics = [Diagnostic {
        rule_id: interner.intern("WARN"),
        severity: Severity::Warn,
        location: Some(rspot_core::DiagnosticLocation {
            source,
            span: Span::new(0, 4),
        }),
        message: "msg".into(),
        why: None,
        fix: None,
    }];

    // Act.
    let output = format_github(&diagnostics, &sources, &interner, Some("src\\app/"));

    // Assert.
    assert_eq!(
        output,
        "::warning file=src/app/sub/a.cs,line=1,endLine=1,title=WARN::msg"
    );
}

#[test]
fn format_json_with_fixes_respects_include_fixes_flag() {
    // Arrange.
    let mut sources = SourceTable::new();
    let source = sources.add("a.s", "Get");
    let mut interner = Interner::new();
    let diagnostics = [Diagnostic {
        rule_id: interner.intern("USE_MAP_GET"),
        severity: Severity::Warn,
        location: Some(rspot_core::DiagnosticLocation {
            source,
            span: Span::new(0, 3),
        }),
        message: "Use MapGet.".into(),
        why: None,
        fix: Some(rspot_core::TextEdit {
            span: Span::new(0, 3),
            replacement: "MapGet".into(),
        }),
    }];

    // Act.
    let with_fixes = super::format_json_with_fixes(&diagnostics, &sources, &interner, true);
    let without_fixes = super::format_json_with_fixes(&diagnostics, &sources, &interner, false);

    // Assert.
    assert!(with_fixes.contains(r#""fix":"#) && with_fixes.contains(r#""replacement": "MapGet""#));
    assert!(!without_fixes.contains(r#""fix":"#));
}

#[test]
fn format_sarif_and_html_include_fixes_only_when_enabled() {
    // Arrange.
    let mut sources = SourceTable::new();
    let source = sources.add("a.s", "Get");
    let mut interner = Interner::new();
    let diagnostics = [Diagnostic {
        rule_id: interner.intern("USE_MAP_GET"),
        severity: Severity::Warn,
        location: Some(rspot_core::DiagnosticLocation {
            source,
            span: Span::new(0, 3),
        }),
        message: "Use MapGet.".into(),
        why: None,
        fix: Some(rspot_core::TextEdit {
            span: Span::new(0, 3),
            replacement: "MapGet".into(),
        }),
    }];
    let on = ReportOptions {
        include_fixes: true,
        ..Default::default()
    };

    let off = ReportOptions {
        include_fixes: false,
        ..Default::default()
    };

    // Act.
    let sarif_on = format_sarif(&diagnostics, &sources, &interner, on);
    let sarif_off = format_sarif(&diagnostics, &sources, &interner, off);
    let html_on = format_html(&diagnostics, &sources, &interner, on);
    let html_off = format_html(&diagnostics, &sources, &interner, off);

    // Assert.
    assert!(sarif_on.contains(r#""fixes":"#) && sarif_on.contains(r#""text": "MapGet""#));
    assert!(!sarif_off.contains(r#""fixes":"#));
    assert!(html_on.contains(r#""fixes":"#) && html_on.contains("fix available"));
    assert!(!html_off.contains(r#""fixes":"#));
}
