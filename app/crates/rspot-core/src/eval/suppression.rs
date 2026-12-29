// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Inline `spot:ignore` comment suppression parsing and diagnostic filtering.
use std::collections::BTreeMap;

use crate::lexer::{CommentSpan, scan_comments};
use crate::{Diagnostic, IgnoreRules, Interner, SourceFile, SourceId, SourcePlan, SourceTable, Span};

const DIRECTIVE: &str = "spot:ignore";

/// Target of an inline `spot:ignore` directive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SuppressionTarget {
    /// Suppresses all rules on the target line (`*`).
    All,

    /// Suppresses a single rule by its identifier.
    Rule(String),
}

impl SuppressionTarget {
    fn matches(&self, rule_id: &str) -> bool {
        match self {
            Self::All => true,
            Self::Rule(name) => name == rule_id,
        }
    }
}

/// A parsed inline `spot:ignore` suppression targeting a 1-based source line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suppression {
    /// 1-based line number suppressed by this directive.
    pub line: u32,

    /// Rule IDs (or wildcard) suppressed on `line`.
    pub targets: Vec<SuppressionTarget>,

    /// Optional human-readable justification following `--` or `:`.
    pub reason: Option<String>,
}

impl Suppression {
    /// Returns `true` if this suppression applies to `rule_id`.
    pub fn matches_rule(&self, rule_id: &str) -> bool {
        self.targets.iter().any(|target| target.matches(rule_id))
    }
}

/// Extracts all valid `spot:ignore` directives from comments declared in `ignore`.
pub fn collect_suppressions(file: &SourceFile, ignore: IgnoreRules<'_>) -> Vec<Suppression> {
    if ignore.comments.is_empty() {
        return Vec::new();
    }

    let text = file.text();
    let mut suppressions = Vec::new();

    for comment in scan_comments(text, ignore) {
        let body = &text[comment.body_start..comment.body_end];
        let target_lines = resolve_target_lines(file, comment);

        for line_text in body.split('\n') {
            let line_text = line_text.strip_suffix('\r').unwrap_or(line_text);

            for (targets, reason) in parse_directives(line_text) {
                for &line in &target_lines {
                    suppressions.push(Suppression {
                        line,
                        targets: targets.clone(),
                        reason: reason.clone(),
                    });
                }
            }
        }
    }

    suppressions
}

/// Removes diagnostics emitted for `file` that match `spot:ignore` directives in `ignore`.
pub(crate) fn filter_file_suppressions(
    diagnostics: &mut Vec<Diagnostic>,
    file: &SourceFile,
    ignore: IgnoreRules<'_>,
    interner: &Interner,
) -> usize {
    if diagnostics.is_empty() || ignore.comments.is_empty() {
        return 0;
    }

    let suppressions = collect_suppressions(file, ignore);

    if suppressions.is_empty() {
        return 0;
    }

    let before = diagnostics.len();
    diagnostics.retain(|diagnostic| {
        let Some(location) = diagnostic.location else {
            return true;
        };
        if location.source != file.id() {
            return true;
        }

        let line = file.position(location.span.start).line;
        let rule_id = interner.resolve(diagnostic.rule_id);

        !suppressions
            .iter()
            .any(|sup| sup.line == line && sup.matches_rule(rule_id))
    });

    before - diagnostics.len()
}

/// A diagnostic removed by an inline `spot:ignore` comment together with the matching directive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuppressedDiagnostic {
    /// The diagnostic that was suppressed.
    pub diagnostic: Diagnostic,

    /// The `spot:ignore` directive that matched the diagnostic.
    pub suppression: Suppression,
}

/// Removes diagnostics suppressed by inline `spot:ignore` comments and returns the number removed.
pub fn filter_suppressed_diagnostics(
    diagnostics: &mut Vec<Diagnostic>,
    plans: &[SourcePlan],
    sources: &SourceTable,
    interner: &Interner,
) -> usize {
    filter_suppressed_diagnostics_detailed(diagnostics, plans, sources, interner).len()
}

/// Removes diagnostics suppressed by inline `spot:ignore` comments and returns each suppressed entry with its reason.
pub fn filter_suppressed_diagnostics_detailed(
    diagnostics: &mut Vec<Diagnostic>,
    plans: &[SourcePlan],
    sources: &SourceTable,
    interner: &Interner,
) -> Vec<SuppressedDiagnostic> {
    if diagnostics.is_empty() {
        return Vec::new();
    }

    let mut by_source: BTreeMap<SourceId, Vec<Suppression>> = BTreeMap::new();

    for diagnostic in diagnostics.iter() {
        let Some(location) = diagnostic.location else {
            continue;
        };
        by_source.entry(location.source).or_insert_with(|| {
            let file = sources.get(location.source);
            let mut collected = Vec::new();

            for plan in plans.iter().filter(|plan| plan.matches_path(file.path())) {
                let ignore = IgnoreRules {
                    comments: &plan.comments,
                    strings: &plan.strings,
                    interpolations: &plan.interpolations,
                };
                collected.extend(collect_suppressions(file, ignore));
            }

            collected
        });
    }

    let mut suppressed = Vec::new();
    let mut kept = Vec::with_capacity(diagnostics.len());

    for diagnostic in diagnostics.drain(..) {
        let matched = diagnostic.location.and_then(|location| {
            by_source.get(&location.source).and_then(|suppressions| {
                if suppressions.is_empty() {
                    return None;
                }

                let line = sources.get(location.source).position(location.span.start).line;
                let rule_id = interner.resolve(diagnostic.rule_id);

                suppressions
                    .iter()
                    .find(|sup| sup.line == line && sup.matches_rule(rule_id))
                    .cloned()
            })
        });

        match matched {
            Some(suppression) => suppressed.push(SuppressedDiagnostic {
                diagnostic,
                suppression,
            }),
            None => kept.push(diagnostic),
        }
    }

    *diagnostics = kept;

    suppressed
}

fn resolve_target_lines(file: &SourceFile, comment: CommentSpan) -> Vec<u32> {
    let text = file.text();
    let start_line = file.line_at(comment.outer_start as u32);
    let end_line = file.end_line(Span::new(comment.outer_start as u32, comment.outer_end as u32));
    let code_before = has_code_before_on_line(text, comment.outer_start);
    let code_after = has_code_after_on_line(text, comment.outer_end);

    if !code_before && !code_after {
        return vec![end_line + 1];
    }

    let mut lines = Vec::new();

    if code_before {
        lines.push(start_line);
    }

    if code_after && (end_line != start_line || lines.is_empty()) {
        lines.push(end_line);
    }

    lines
}

fn has_code_before_on_line(source: &str, offset: usize) -> bool {
    let line_start = source[..offset].rfind(['\n', '\r']).map_or(0, |idx| idx + 1);

    source[line_start..offset].chars().any(|ch| !ch.is_whitespace())
}

fn has_code_after_on_line(source: &str, offset: usize) -> bool {
    let line_end = source[offset..]
        .find(['\n', '\r'])
        .map_or(source.len(), |rel| offset + rel);

    source[offset..line_end].chars().any(|ch| !ch.is_whitespace())
}

fn parse_directives(line: &str) -> Vec<(Vec<SuppressionTarget>, Option<String>)> {
    let mut results = Vec::new();
    let mut search_from = 0;

    while let Some(rel) = line[search_from..].find(DIRECTIVE) {
        let start = search_from + rel;
        let preceded_ok = start == 0 || line[..start].chars().next_back().is_some_and(|ch| !is_ident_char(ch));
        let after = start + DIRECTIVE.len();
        search_from = after;

        if !preceded_ok {
            continue;
        }

        let rest = &line[after..];
        let trimmed = rest.trim_start_matches([' ', '\t']);

        // Require horizontal whitespace between `spot:ignore` and its first target.
        if trimmed.len() == rest.len() {
            continue;
        }

        if let Some(parsed) = parse_target_list(trimmed) {
            results.push(parsed);
        }
    }

    results
}

fn parse_target_list(input: &str) -> Option<(Vec<SuppressionTarget>, Option<String>)> {
    let mut rest = input;
    let mut targets = Vec::new();
    let mut reason = None;

    loop {
        rest = rest.trim_start_matches([' ', '\t']);

        if rest.is_empty() {
            break;
        }

        if let Some(after_dash) = rest.strip_prefix("--") {
            let text = after_dash.trim_matches([' ', '\t']);
            if !text.is_empty() {
                reason = Some(text.to_string());
            }
            break;
        }

        let (target, next) = parse_single_target(rest)?;
        targets.push(target);
        rest = next;

        if let Some(after_colon) = rest.strip_prefix(':') {
            let text = after_colon.trim_matches([' ', '\t']);
            if !text.is_empty() {
                reason = Some(text.to_string());
            }
            break;
        }

        let after_ws = rest.trim_start_matches([' ', '\t']);

        if after_ws.is_empty() {
            break;
        }

        if let Some(after_dash) = after_ws.strip_prefix("--") {
            let text = after_dash.trim_matches([' ', '\t']);
            if !text.is_empty() {
                reason = Some(text.to_string());
            }
            break;
        }

        if let Some(after_comma) = after_ws.strip_prefix(',') {
            rest = after_comma;
            continue;
        }

        if after_ws.len() == rest.len() {
            break;
        }

        if peek_is_target(after_ws) {
            rest = after_ws;
            continue;
        }

        break;
    }

    if targets.is_empty() {
        return None;
    }

    Some((targets, reason))
}

fn parse_single_target(input: &str) -> Option<(SuppressionTarget, &str)> {
    if let Some(rest) = input.strip_prefix('*') {
        return Some((SuppressionTarget::All, rest));
    }

    let mut chars = input.char_indices();
    let (_, first) = chars.next()?;

    if !is_ident_start(first) {
        return None;
    }

    let mut end = first.len_utf8();

    for (idx, ch) in chars {
        if is_ident_char(ch) {
            end = idx + ch.len_utf8();
        } else {
            break;
        }
    }

    Some((SuppressionTarget::Rule(input[..end].to_string()), &input[end..]))
}

fn peek_is_target(input: &str) -> bool {
    parse_single_target(input).is_some()
}

fn is_ident_start(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ch == '_'
}

fn is_ident_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

#[cfg(test)]
mod tests {
    use super::{Suppression, SuppressionTarget, collect_suppressions, filter_suppressed_diagnostics};
    use crate::{
        CommentSpec, Diagnostic, IgnoreRules, Interner, InterpSpec, Severity, SourceTable, Span, StringEscape,
        StringSpec, lower_source, parse_definition_file,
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
}
