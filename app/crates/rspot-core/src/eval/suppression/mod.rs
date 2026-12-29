// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Inline `spot:ignore` comment suppression collection and diagnostic filtering.
mod directive;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use crate::lexer::{CommentSpan, scan_comments};
use crate::{Diagnostic, IgnoreRules, Interner, SourceFile, SourceId, SourcePlan, SourceTable, Span};

use directive::parse_directives;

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

        collect_comment_suppressions(body, &target_lines, &mut suppressions);
    }

    suppressions
}

fn collect_comment_suppressions(body: &str, target_lines: &[u32], out: &mut Vec<Suppression>) {
    for line_text in body.split('\n') {
        let line_text = line_text.strip_suffix('\r').unwrap_or(line_text);

        push_directive_suppressions(line_text, target_lines, out);
    }
}

fn push_directive_suppressions(line_text: &str, target_lines: &[u32], out: &mut Vec<Suppression>) {
    for (targets, reason) in parse_directives(line_text) {
        for &line in target_lines {
            out.push(Suppression {
                line,
                targets: targets.clone(),
                reason: reason.clone(),
            });
        }
    }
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

    let by_source = index_suppressions_by_source(diagnostics, plans, sources);
    let mut suppressed = Vec::new();
    let mut kept = Vec::with_capacity(diagnostics.len());

    for diagnostic in diagnostics.drain(..) {
        if let Some(suppression) = find_matching_suppression(&diagnostic, &by_source, sources, interner) {
            suppressed.push(SuppressedDiagnostic {
                diagnostic,
                suppression,
            });
        } else {
            kept.push(diagnostic);
        }
    }

    *diagnostics = kept;

    suppressed
}

fn index_suppressions_by_source(
    diagnostics: &[Diagnostic],
    plans: &[SourcePlan],
    sources: &SourceTable,
) -> BTreeMap<SourceId, Vec<Suppression>> {
    let mut by_source = BTreeMap::new();

    for diagnostic in diagnostics {
        let Some(location) = diagnostic.location else {
            continue;
        };

        by_source
            .entry(location.source)
            .or_insert_with(|| collect_source_suppressions(sources.get(location.source), plans));
    }

    by_source
}

fn collect_source_suppressions(file: &SourceFile, plans: &[SourcePlan]) -> Vec<Suppression> {
    let mut collected = Vec::new();

    for plan in plans.iter().filter(|plan| plan.matches_path(file.path())) {
        let ignore = IgnoreRules {
            comments: &plan.comments,
            comment_exceptions: &plan.comment_exceptions,
            strings: &plan.strings,
            interpolations: &plan.interpolations,
        };

        collected.extend(collect_suppressions(file, ignore));
    }

    collected
}

fn find_matching_suppression(
    diagnostic: &Diagnostic,
    by_source: &BTreeMap<SourceId, Vec<Suppression>>,
    sources: &SourceTable,
    interner: &Interner,
) -> Option<Suppression> {
    let location = diagnostic.location?;
    let suppressions = by_source.get(&location.source)?;

    if suppressions.is_empty() {
        return None;
    }

    let line = sources.get(location.source).position(location.span.start).line;
    let rule_id = interner.resolve(diagnostic.rule_id);

    suppressions
        .iter()
        .find(|sup| sup.line == line && sup.matches_rule(rule_id))
        .cloned()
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
