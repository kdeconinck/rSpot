// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Unit tests for `rspot analyze` worker scheduling, option parsing, and rendering.
use std::time::Duration;

use rspot_core::{
    Diagnostic, Interner, Severity, SourceTable, Span, lower_cross_fact_plan, lower_derived_rules,
    lower_group_rules_with_derived, lower_join_rules_with_derived, lower_query_rules, lower_source,
    parse_definition_file,
};

use super::render::{
    FindingOptions, SeverityCounts, SummaryNotes, format_grouped_by_diagnostic, format_grouped_by_file, format_summary,
};

use super::runner::{default_worker_count, run_suite_with_workers};
use super::{GroupBy, parse_group_by};
use crate::definition::CompiledSuite;
use crate::filter::RuleFilter;

fn compile_suite(definition: &str) -> CompiledSuite {
    let ast = parse_definition_file(definition).unwrap();
    let mut interner = Interner::new();
    let mut plans = Vec::new();

    for source_ast in ast.all_sources() {
        plans.push(lower_source(source_ast, &mut interner).unwrap());
    }

    let derives = lower_derived_rules(&ast.derive_rules, &plans, &interner).unwrap();
    let cross_plan = lower_cross_fact_plan(&plans, &derives, &interner).unwrap();
    let joins = lower_join_rules_with_derived(&ast.join_rules, &plans, &derives, &mut interner).unwrap();
    let groups = lower_group_rules_with_derived(&ast.group_rules, &plans, &derives, &mut interner).unwrap();
    let queries = lower_query_rules(&ast.query_rules, &plans, &derives, &mut interner).unwrap();
    let require_any =
        rspot_core::lower_require_any_rules(&ast.require_any_rules, &plans, &derives, &mut interner).unwrap();

    CompiledSuite {
        defines: Vec::new(),
        file_sets: Vec::new(),
        patterns: Vec::new(),
        expansions: Vec::new(),
        plans,
        derives,
        cross_plan,
        joins,
        groups,
        queries,
        require_any,
        interner,
    }
}

fn diagnostic_keys(diagnostics: &[Diagnostic], sources: &SourceTable, interner: &Interner) -> Vec<String> {
    diagnostics
        .iter()
        .map(|d| {
            let loc = match d.location {
                Some(loc) => format!(
                    "{}@{}..{}",
                    sources.get(loc.source).path(),
                    loc.span.start,
                    loc.span.end
                ),
                None => "Repository".to_string(),
            };

            format!("{loc}:{:?}:{}:{}", d.severity, interner.resolve(d.rule_id), d.message)
        })
        .collect()
}

#[test]
fn default_worker_count_small_batch_returns_one() {
    // Arrange.
    let file_count = 15;

    // Act.
    let workers = default_worker_count(file_count);

    // Assert.
    assert_eq!(workers, 1);
}

#[test]
fn default_worker_count_large_batch_stays_within_bounds() {
    // Arrange.
    let file_count = 64;

    // Act.
    let workers = default_worker_count(file_count);

    // Assert.
    assert!((1..=file_count).contains(&workers));
}

#[test]
fn run_suite_with_workers_matches_sequential_diagnostics() {
    // Arrange.
    let suite = compile_suite(
        r#"
source App from "src/**/*.app" {
  fact Route match "route" path:str
  error NO_TODO forbid "TODO" message "Remove TODO."
  warn SHORT_ROUTE for each r in Route where r.path.unquote() == "/a" message "Short route '{r.path}'."
  error DUP_ROUTE unique Route by (path) message "Duplicate route '{path}'."
}
source Doc from "docs/**/*.doc" {
  fact Entry match "doc" path:str
}
warn MISSING_DOC require App.Route matching Doc.Entry on (path) message "Missing doc for '{path}'."
"#,
    );

    let mut sources = SourceTable::new();

    for idx in (0..24).rev() {
        let route = if idx % 6 == 0 {
            "/a".to_string()
        } else {
            format!("/r{idx:02}")
        };

        let todo = if idx % 3 == 0 { "\nTODO" } else { "" };

        sources.add(format!("src/file_{idx:02}.app"), format!("route \"{route}\"{todo}"));

        if idx % 2 == 0 {
            sources.add(format!("docs/file_{idx:02}.doc"), format!("doc \"{route}\""));
        }
    }

    // Act.
    let (sequential, _) = run_suite_with_workers(&suite, &sources, Some(1), None, &RuleFilter::default()).unwrap();
    let (parallel, _) = run_suite_with_workers(&suite, &sources, Some(4), None, &RuleFilter::default()).unwrap();

    // Assert.
    assert_eq!(
        diagnostic_keys(&parallel, &sources, &suite.interner),
        diagnostic_keys(&sequential, &sources, &suite.interner)
    );
}

#[test]
fn run_suite_with_workers_matches_sequential_errors() {
    // Arrange.
    let suite = compile_suite(
        r#"
source Txt from "**/*.txt" {
  error BAD_CMP forbid "x" where true < false message "Broken rule."
}
"#,
    );
    let mut sources = SourceTable::new();
    for idx in (0..20).rev() {
        sources.add(format!("dir/f_{idx:02}.txt"), "x");
    }

    // Act.
    let sequential: Vec<String> = run_suite_with_workers(&suite, &sources, Some(1), None, &RuleFilter::default())
        .unwrap_err()
        .into_iter()
        .map(|e| format!("{}:{}:{}", e.file_path, e.span.start, e.message))
        .collect();
    let parallel: Vec<String> = run_suite_with_workers(&suite, &sources, Some(4), None, &RuleFilter::default())
        .unwrap_err()
        .into_iter()
        .map(|e| format!("{}:{}:{}", e.file_path, e.span.start, e.message))
        .collect();

    // Assert.
    assert_eq!(parallel, sequential);
}

#[test]
fn parse_group_by_defaults_to_diagnostic() {
    // Arrange.
    let value = None;

    // Act.
    let mode = parse_group_by(value).unwrap();

    // Assert.
    assert_eq!(mode, GroupBy::Diagnostic);
}

#[test]
fn parse_group_by_accepts_file_mode() {
    // Arrange.
    let value = Some("file");

    // Act.
    let mode = parse_group_by(value).unwrap();

    // Assert.
    assert_eq!(mode, GroupBy::File);
}

#[test]
fn parse_group_by_rejects_unknown_value() {
    // Arrange.
    let value = Some("line");

    // Act.
    let err = parse_group_by(value).unwrap_err();

    // Assert.
    assert_eq!(
        err,
        "Invalid value for '--group-by': 'line'. Expected 'file' or 'diagnostic'."
    );
}

#[test]
fn format_grouped_by_file_groups_and_dims_descriptions() {
    // Arrange.
    let mut sources = SourceTable::new();
    let source = sources.add("app.rego", "input\nother");
    let mut interner = Interner::new();
    let diagnostics = [
        Diagnostic {
            rule_id: interner.intern("REQ"),
            severity: Severity::Error,
            location: Some(rspot_core::DiagnosticLocation {
                source,
                span: Span::new(0, 5),
            }),
            message: "Missing check.".to_string(),
            why: Some("Guards every request.".to_string()),
            fix: None,
        },
        Diagnostic {
            rule_id: interner.intern("HINT"),
            severity: Severity::Warn,
            location: Some(rspot_core::DiagnosticLocation {
                source,
                span: Span::new(6, 11),
            }),
            message: "Check style.".to_string(),
            why: None,
            fix: None,
        },
    ];

    // Act.
    let rendered = format_grouped_by_file(
        &diagnostics,
        &sources,
        &interner,
        FindingOptions {
            color: true,
            show_snippets: true,
        },
    );

    // Assert.
    assert_eq!(
        rendered,
        concat!(
            "\x1b[1mapp.rego\x1b[0m \x1b[90m(2)\x1b[0m\n\n",
            "  \x1b[90m1:1\x1b[0m  \x1b[1;31m×\x1b[0m \x1b[1mREQ\x1b[0m   \x1b[37mMissing check.\x1b[0m\n",
            "               \x1b[90mGuards every request.\x1b[0m\n\n",
            "               \x1b[90m1 |\x1b[0m input\n",
            "                 | \x1b[1;31m^^^^^\x1b[0m\n\n",
            "  \x1b[90m2:1\x1b[0m  \x1b[1;33m▲\x1b[0m \x1b[1mHINT\x1b[0m  \x1b[37mCheck style.\x1b[0m\n\n",
            "               \x1b[90m2 |\x1b[0m other\n",
            "                 | \x1b[1;33m^^^^^\x1b[0m"
        )
    );
}

#[test]
fn format_grouped_by_file_without_snippets_renders_compact_rows() {
    // Arrange.
    let mut sources = SourceTable::new();
    let source = sources.add("app.rego", "input\nother");
    let mut interner = Interner::new();
    let diagnostics = [
        Diagnostic {
            rule_id: interner.intern("REQ"),
            severity: Severity::Error,
            location: Some(rspot_core::DiagnosticLocation {
                source,
                span: Span::new(0, 5),
            }),
            message: "Missing check.".to_string(),
            why: Some("Guards every request.".to_string()),
            fix: None,
        },
        Diagnostic {
            rule_id: interner.intern("HINT"),
            severity: Severity::Warn,
            location: Some(rspot_core::DiagnosticLocation {
                source,
                span: Span::new(6, 11),
            }),
            message: "Check style.".to_string(),
            why: None,
            fix: None,
        },
    ];

    // Act.
    let rendered = format_grouped_by_file(
        &diagnostics,
        &sources,
        &interner,
        FindingOptions {
            color: true,
            show_snippets: false,
        },
    );

    // Assert.
    assert_eq!(
        rendered,
        concat!(
            "\x1b[1mapp.rego\x1b[0m \x1b[90m(2)\x1b[0m\n\n",
            "  \x1b[90m1:1\x1b[0m  \x1b[1;31m×\x1b[0m \x1b[1mREQ\x1b[0m   \x1b[37mMissing check.\x1b[0m\n",
            "               \x1b[90mGuards every request.\x1b[0m\n\n",
            "  \x1b[90m2:1\x1b[0m  \x1b[1;33m▲\x1b[0m \x1b[1mHINT\x1b[0m  \x1b[37mCheck style.\x1b[0m"
        )
    );
}

#[test]
fn format_grouped_by_file_repository_omits_location_gap() {
    // Arrange.
    let sources = SourceTable::new();
    let mut interner = Interner::new();
    let diagnostics = [Diagnostic {
        rule_id: interner.intern("NO_LICENSE"),
        severity: Severity::Error,
        location: None,
        message: "Missing LICENSE.".to_string(),
        why: None,
        fix: None,
    }];

    // Act.
    let rendered = format_grouped_by_file(
        &diagnostics,
        &sources,
        &interner,
        FindingOptions {
            color: true,
            show_snippets: false,
        },
    );

    // Assert.
    assert_eq!(
        rendered,
        concat!(
            "\x1b[1mRepository\x1b[0m \x1b[90m(1)\x1b[0m\n\n",
            "  \x1b[1;31m×\x1b[0m \x1b[1mNO_LICENSE\x1b[0m  \x1b[37mMissing LICENSE.\x1b[0m"
        )
    );
}

#[test]
fn format_grouped_by_diagnostic_orders_errors_before_warnings() {
    // Arrange.
    let mut sources = SourceTable::new();
    let first = sources.add("a.rego", "x");
    let second = sources.add("b.rego", "y");
    let mut interner = Interner::new();
    let diagnostics = [
        Diagnostic {
            rule_id: interner.intern("STYLE"),
            severity: Severity::Warn,
            location: Some(rspot_core::DiagnosticLocation {
                source: first,
                span: Span::new(0, 1),
            }),
            message: "Warn msg.".to_string(),
            why: None,
            fix: None,
        },
        Diagnostic {
            rule_id: interner.intern("REQ"),
            severity: Severity::Error,
            location: Some(rspot_core::DiagnosticLocation {
                source: second,
                span: Span::new(0, 1),
            }),
            message: "Error msg.".to_string(),
            why: None,
            fix: None,
        },
    ];

    // Act.
    let rendered = format_grouped_by_diagnostic(
        &diagnostics,
        &sources,
        &interner,
        FindingOptions {
            color: false,
            show_snippets: true,
        },
    );

    // Assert.
    assert_eq!(
        rendered,
        concat!(
            "[Error] REQ (1)\n\n",
            "  b.rego@1:1 - Error msg.\n\n    1 | y\n      | ^\n\n",
            "[Warn] STYLE (1)\n\n",
            "  a.rego@1:1 - Warn msg.\n\n    1 | x\n      | ^"
        )
    );
}

#[test]
fn format_grouped_by_diagnostic_color_dims_details_and_lists_locations() {
    // Arrange.
    let mut sources = SourceTable::new();
    let first = sources.add("a.rego", "x\ny");
    let second = sources.add("b.rego", "z");
    let mut interner = Interner::new();
    let rule_id = interner.intern("REQ");
    let diagnostics = [
        Diagnostic {
            rule_id,
            severity: Severity::Error,
            location: Some(rspot_core::DiagnosticLocation {
                source: first,
                span: Span::new(0, 1),
            }),
            message: "Missing check.".to_string(),
            why: Some("Guards every request.".to_string()),
            fix: None,
        },
        Diagnostic {
            rule_id,
            severity: Severity::Error,
            location: Some(rspot_core::DiagnosticLocation {
                source: first,
                span: Span::new(2, 3),
            }),
            message: "Missing check.".to_string(),
            why: Some("Guards every request.".to_string()),
            fix: None,
        },
        Diagnostic {
            rule_id,
            severity: Severity::Error,
            location: Some(rspot_core::DiagnosticLocation {
                source: second,
                span: Span::new(0, 1),
            }),
            message: "Missing check.".to_string(),
            why: Some("Guards every request.".to_string()),
            fix: None,
        },
    ];

    // Act.
    let rendered = format_grouped_by_diagnostic(
        &diagnostics,
        &sources,
        &interner,
        FindingOptions {
            color: true,
            show_snippets: false,
        },
    );

    // Assert.
    assert_eq!(
        rendered,
        concat!(
            "\x1b[1;31m×\x1b[0m \x1b[1mREQ\x1b[0m \x1b[90m(3)\x1b[0m\n\n",
            "\x1b[90m    Description: \x1b[0m\x1b[90mMissing check.\x1b[0m\n",
            "\x1b[90m    Why?         \x1b[0m\x1b[90mGuards every request.\x1b[0m\n\n",
            "    - a.rego@1:1\n",
            "    - a.rego@2:1\n",
            "    - b.rego@1:1"
        )
    );
}

#[test]
fn format_grouped_by_diagnostic_color_with_snippets_lists_locations() {
    // Arrange.
    let mut sources = SourceTable::new();
    let first = sources.add("a.rego", "x");
    let second = sources.add("b.rego", "y");
    let mut interner = Interner::new();
    let rule_id = interner.intern("REQ");
    let diagnostics = [
        Diagnostic {
            rule_id,
            severity: Severity::Warn,
            location: Some(rspot_core::DiagnosticLocation {
                source: first,
                span: Span::new(0, 1),
            }),
            message: "Check value.".to_string(),
            why: None,
            fix: None,
        },
        Diagnostic {
            rule_id,
            severity: Severity::Warn,
            location: Some(rspot_core::DiagnosticLocation {
                source: second,
                span: Span::new(0, 1),
            }),
            message: "Check value.".to_string(),
            why: None,
            fix: None,
        },
    ];

    // Act.
    let rendered = format_grouped_by_diagnostic(
        &diagnostics,
        &sources,
        &interner,
        FindingOptions {
            color: true,
            show_snippets: true,
        },
    );

    // Assert.
    assert_eq!(
        rendered,
        concat!(
            "\x1b[1;33m▲\x1b[0m \x1b[1mREQ\x1b[0m \x1b[90m(2)\x1b[0m\n\n",
            "\x1b[90m    Description: \x1b[0m\x1b[90mCheck value.\x1b[0m\n\n",
            "    - a.rego@1:1\n",
            "      \x1b[90m1 |\x1b[0m x\n",
            "        | \x1b[1;33m^\x1b[0m\n\n",
            "    - b.rego@1:1\n",
            "      \x1b[90m1 |\x1b[0m y\n",
            "        | \x1b[1;33m^\x1b[0m"
        )
    );
}

#[test]
fn format_grouped_by_diagnostic_color_repository_finding_lists_repository() {
    // Arrange.
    let sources = SourceTable::new();
    let mut interner = Interner::new();
    let diagnostics = [Diagnostic {
        rule_id: interner.intern("NO_LICENSE"),
        severity: Severity::Error,
        location: None,
        message: "Missing LICENSE.".to_string(),
        why: None,
        fix: None,
    }];

    // Act.
    let rendered = format_grouped_by_diagnostic(
        &diagnostics,
        &sources,
        &interner,
        FindingOptions {
            color: true,
            show_snippets: false,
        },
    );

    // Assert.
    assert_eq!(
        rendered,
        concat!(
            "\x1b[1;31m×\x1b[0m \x1b[1mNO_LICENSE\x1b[0m \x1b[90m(1)\x1b[0m\n\n",
            "\x1b[90m    Description: \x1b[0m\x1b[90mMissing LICENSE.\x1b[0m\n\n",
            "    - Repository"
        )
    );
}

#[test]
fn format_summary_without_color_emits_plain_text() {
    // Arrange.
    let counts = SeverityCounts {
        errors: 1,
        warnings: 2,
        info: 3,
    };

    // Act.
    let line = format_summary(156, &counts, SummaryNotes::default(), Duration::from_millis(422), false);

    // Assert.
    assert_eq!(
        line,
        "Analyzed 156 file(s): 1 error(s), 2 warning(s), 3 info - Analysis took 0.422 seconds."
    );
}

#[test]
fn format_summary_with_nonzero_counts_styles_each_severity() {
    // Arrange.
    let counts = SeverityCounts {
        errors: 1,
        warnings: 2,
        info: 3,
    };

    // Act.
    let line = format_summary(156, &counts, SummaryNotes::default(), Duration::from_millis(422), true);

    // Assert.
    assert_eq!(
        line,
        concat!(
            "\x1b[1;31m×\x1b[0m \x1b[1mSummary\x1b[0m  ",
            "\x1b[1;31m1 error(s)\x1b[0m \x1b[90m·\x1b[0m ",
            "\x1b[1;33m2 warning(s)\x1b[0m \x1b[90m·\x1b[0m ",
            "\x1b[36m3 info\x1b[0m \x1b[90m·\x1b[0m ",
            "156 file(s) \x1b[90m·\x1b[0m \x1b[90m0.422s\x1b[0m"
        )
    );
}

#[test]
fn format_summary_with_zero_counts_dims_counts() {
    // Arrange.
    let counts = SeverityCounts {
        errors: 0,
        warnings: 0,
        info: 0,
    };

    // Act.
    let line = format_summary(10, &counts, SummaryNotes::default(), Duration::from_millis(12), true);

    // Assert.
    assert_eq!(
        line,
        concat!(
            "\x1b[1;32m✓\x1b[0m \x1b[1;32mAll clear\x1b[0m  ",
            "\x1b[90m0 error(s)\x1b[0m \x1b[90m·\x1b[0m ",
            "\x1b[90m0 warning(s)\x1b[0m \x1b[90m·\x1b[0m ",
            "\x1b[90m0 info\x1b[0m \x1b[90m·\x1b[0m ",
            "10 file(s) \x1b[90m·\x1b[0m \x1b[90m0.012s\x1b[0m"
        )
    );
}
