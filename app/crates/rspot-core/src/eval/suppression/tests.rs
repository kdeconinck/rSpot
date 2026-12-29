// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Unit tests for inline `spot:ignore` suppression parsing and filtering.
use super::{Suppression, SuppressionTarget, collect_suppressions, filter_suppressed_diagnostics};
use crate::{
    CommentSpec, Diagnostic, IgnoreRules, Interner, InterpSpec, Severity, SourceTable, Span, StringEscape, StringSpec,
    lower_source, parse_definition_file,
};

fn line_and_block_comments() -> Vec<CommentSpec> {
    vec![
        CommentSpec::Line {
            prefix: "//".to_string(),
        },
        CommentSpec::Block {
            start: "/*".to_string(),
            end: "*/".to_string(),
        },
    ]
}

fn double_quoted_strings() -> Vec<StringSpec> {
    vec![StringSpec {
        start: "\"".to_string(),
        end: "\"".to_string(),
        escape: StringEscape::Backslash,
    }]
}

#[test]
fn collect_suppressions_trailing_line_comment_targets_same_line() {
    // Arrange.
    let mut sources = SourceTable::new();
    let id = sources.add("a.cs", "var x = 1; // spot:ignore NO_VAR\n");
    let comments = line_and_block_comments();
    let ignore = IgnoreRules {
        comments: &comments,
        ..IgnoreRules::default()
    };

    // Act.
    let found = collect_suppressions(sources.get(id), ignore);

    // Assert.
    assert_eq!(
        found,
        vec![Suppression {
            line: 1,
            targets: vec![SuppressionTarget::Rule("NO_VAR".to_string())],
            reason: None,
        }]
    );
}

#[test]
fn collect_suppressions_standalone_line_comment_targets_next_line() {
    // Arrange.
    let mut sources = SourceTable::new();
    let id = sources.add("a.cs", "  // spot:ignore NO_TODO\n  TODO\n");
    let comments = line_and_block_comments();
    let ignore = IgnoreRules {
        comments: &comments,
        ..IgnoreRules::default()
    };

    // Act.
    let found = collect_suppressions(sources.get(id), ignore);

    // Assert.
    assert_eq!(found[0].line, 2);
}

#[test]
fn collect_suppressions_multiple_comma_and_space_targets_with_reason() {
    // Arrange.
    let mut sources = SourceTable::new();
    let id = sources.add("a.cs", "// spot:ignore RULE_A, RULE_B RULE_C -- legacy code\n");
    let comments = line_and_block_comments();
    let ignore = IgnoreRules {
        comments: &comments,
        ..IgnoreRules::default()
    };

    // Act.
    let found = collect_suppressions(sources.get(id), ignore);

    // Assert.
    assert_eq!(
        found,
        vec![Suppression {
            line: 2,
            targets: vec![
                SuppressionTarget::Rule("RULE_A".to_string()),
                SuppressionTarget::Rule("RULE_B".to_string()),
                SuppressionTarget::Rule("RULE_C".to_string()),
            ],
            reason: Some("legacy code".to_string()),
        }]
    );
}

#[test]
fn collect_suppressions_colon_separator_captures_reason() {
    // Arrange.
    let mut sources = SourceTable::new();
    let id = sources.add("a.cs", "TODO // spot:ignore NO_TODO: tracked in #42\n");
    let comments = line_and_block_comments();
    let ignore = IgnoreRules {
        comments: &comments,
        ..IgnoreRules::default()
    };

    // Act.
    let found = collect_suppressions(sources.get(id), ignore);

    // Assert.
    assert_eq!(found[0].reason.as_deref(), Some("tracked in #42"));
}

#[test]
fn collect_suppressions_wildcard_matches_any_rule() {
    // Arrange.
    let mut sources = SourceTable::new();
    let id = sources.add("a.cs", "// spot:ignore *\n");
    let comments = line_and_block_comments();
    let ignore = IgnoreRules {
        comments: &comments,
        ..IgnoreRules::default()
    };

    // Act.
    let found = collect_suppressions(sources.get(id), ignore);

    // Assert.
    assert!(found[0].matches_rule("ANY_RULE"));
}

#[test]
fn collect_suppressions_comment_inside_string_is_ignored() {
    // Arrange.
    let mut sources = SourceTable::new();
    let id = sources.add("a.cs", "var s = \"// spot:ignore NO_TODO\";\n");
    let comments = line_and_block_comments();
    let strings = double_quoted_strings();
    let ignore = IgnoreRules {
        comments: &comments,
        strings: &strings,
        ..IgnoreRules::default()
    };

    // Act.
    let found = collect_suppressions(sources.get(id), ignore);

    // Assert.
    assert!(found.is_empty());
}

#[test]
fn collect_suppressions_comment_inside_interpolation_hole_is_honored() {
    // Arrange.
    let mut sources = SourceTable::new();
    let id = sources.add("a.cs", "var s = $\"{/* spot:ignore NO_TODO */ x}\";\n");
    let comments = line_and_block_comments();
    let strings = double_quoted_strings();
    let interps = vec![InterpSpec {
        prefix: "$\"".to_string(),
        end: "\"".to_string(),
        expr_open: "{".to_string(),
        nest_open: '{',
        expr_close: '}',
        escape: StringEscape::Backslash,
    }];
    let ignore = IgnoreRules {
        comments: &comments,
        comment_exceptions: &[],
        strings: &strings,
        interpolations: &interps,
    };

    // Act.
    let found = collect_suppressions(sources.get(id), ignore);

    // Assert.
    assert_eq!(found[0].line, 1);
}

#[test]
fn collect_suppressions_multiline_standalone_block_comment_targets_following_line() {
    // Arrange.
    let mut sources = SourceTable::new();
    let id = sources.add("a.cs", "/*\n * spot:ignore NO_TODO\n */\nTODO\n");
    let comments = line_and_block_comments();
    let ignore = IgnoreRules {
        comments: &comments,
        ..IgnoreRules::default()
    };

    // Act.
    let found = collect_suppressions(sources.get(id), ignore);

    // Assert.
    assert_eq!(found[0].line, 4);
}

#[test]
fn collect_suppressions_prefix_block_comment_targets_same_line() {
    // Arrange.
    let mut sources = SourceTable::new();
    let id = sources.add("a.cs", "/* spot:ignore NO_TODO */ TODO\n");
    let comments = line_and_block_comments();
    let ignore = IgnoreRules {
        comments: &comments,
        ..IgnoreRules::default()
    };

    // Act.
    let found = collect_suppressions(sources.get(id), ignore);

    // Assert.
    assert_eq!(found[0].line, 1);
}

#[test]
fn collect_suppressions_without_comment_rules_returns_empty() {
    // Arrange.
    let mut sources = SourceTable::new();
    let id = sources.add("a.txt", "// spot:ignore NO_TODO\nTODO\n");

    // Act.
    let found = collect_suppressions(sources.get(id), IgnoreRules::default());

    // Assert.
    assert!(found.is_empty());
}

#[test]
fn collect_suppressions_prose_without_target_is_ignored() {
    // Arrange.
    let mut sources = SourceTable::new();
    let id = sources.add("a.cs", "// spot:ignore: not a directive\n// my_spot:ignore RULE\n");
    let comments = line_and_block_comments();
    let ignore = IgnoreRules {
        comments: &comments,
        ..IgnoreRules::default()
    };

    // Act.
    let found = collect_suppressions(sources.get(id), ignore);

    // Assert.
    assert!(found.is_empty());
}

#[test]
fn collect_suppressions_comment_ending_with_multibyte_char_targets_next_line() {
    // Arrange.
    let mut sources = SourceTable::new();
    let id = sources.add("a.cs", "// spot:ignore NO_TODO -- café —\nTODO\n");
    let comments = line_and_block_comments();
    let ignore = IgnoreRules {
        comments: &comments,
        ..IgnoreRules::default()
    };

    // Act.
    let found = collect_suppressions(sources.get(id), ignore);

    // Assert.
    assert_eq!(found[0].line, 2);
}

#[test]
fn filter_suppressed_diagnostics_removes_only_matching_rule_and_line() {
    // Arrange.
    let parsed = parse_definition_file(
        r#"
source Code from "**/*.cs" {
  ignore comments "//"
  warn NO_TODO forbid "TODO" message "m"
  warn NO_FIXME forbid "FIXME" message "m"
}
"#,
    )
    .unwrap();
    let mut interner = Interner::new();
    let plan = lower_source(parsed.source.as_ref().unwrap(), &mut interner).unwrap();
    let mut sources = SourceTable::new();
    let id = sources.add("a.cs", "// spot:ignore NO_TODO\nTODO FIXME\nTODO\n");
    let mut diagnostics = vec![
        Diagnostic {
            rule_id: interner.intern("NO_TODO"),
            severity: Severity::Warn,
            location: Some(crate::DiagnosticLocation {
                source: id,
                span: Span::new(23, 27),
            }),
            message: "m".to_string(),
            why: None,
            fix: None,
        },
        Diagnostic {
            rule_id: interner.intern("NO_FIXME"),
            severity: Severity::Warn,
            location: Some(crate::DiagnosticLocation {
                source: id,
                span: Span::new(28, 33),
            }),
            message: "m".to_string(),
            why: None,
            fix: None,
        },
        Diagnostic {
            rule_id: interner.intern("NO_TODO"),
            severity: Severity::Warn,
            location: Some(crate::DiagnosticLocation {
                source: id,
                span: Span::new(34, 38),
            }),
            message: "m".to_string(),
            why: None,
            fix: None,
        },
    ];

    // Act.
    let removed = filter_suppressed_diagnostics(&mut diagnostics, &[plan], &sources, &interner);

    // Assert.
    assert_eq!(removed, 1);
    assert_eq!(diagnostics.len(), 2);
    assert_eq!(interner.resolve(diagnostics[0].rule_id), "NO_FIXME");
    assert_eq!(
        sources
            .get(id)
            .position(diagnostics[1].location.unwrap().span.start)
            .line,
        3
    );
}
