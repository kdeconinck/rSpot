// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! GitHub Actions workflow command annotations for pull request diffs.
use rspot_core::{Diagnostic, Interner, Severity, SourceTable};

/// Renders diagnostics as GitHub Actions annotation lines without a summary.
///
/// Prepends `path_prefix` using `/` separators when provided. Omits `col` and
/// `endColumn` because GitHub's workflow commands documentation does not state
/// whether `endColumn` is inclusive or exclusive.
pub fn format_github(
    diagnostics: &[Diagnostic],
    sources: &SourceTable,
    interner: &Interner,
    path_prefix: Option<&str>,
) -> String {
    diagnostics
        .iter()
        .map(|diagnostic| annotation(diagnostic, sources, interner, path_prefix))
        .collect::<Vec<_>>()
        .join("\n")
}

fn annotation(
    diagnostic: &Diagnostic,
    sources: &SourceTable,
    interner: &Interner,
    path_prefix: Option<&str>,
) -> String {
    let level = command_level(diagnostic.severity);
    let title = escape_property(interner.resolve(diagnostic.rule_id));
    let message = diagnostic.why.as_ref().map_or_else(
        || diagnostic.message.clone(),
        |why| format!("{}\n{why}", diagnostic.message),
    );

    let text = escape_annotation_text(&message);

    match diagnostic.location {
        Some(loc) => {
            let file = sources.get(loc.source);
            let start = file.position(loc.span.start);
            let end = file.position(loc.span.end);
            let path = escape_property(&prefixed_path(path_prefix, file.path()));

            format!(
                "::{level} file={path},line={},endLine={},title={title}::{text}",
                start.line, end.line
            )
        }
        None => format!("::{level} title={title}::{text}"),
    }
}

fn command_level(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warn => "warning",
        Severity::Info => "notice",
    }
}

fn prefixed_path(prefix: Option<&str>, path: &str) -> String {
    let normalized_path = path.replace('\\', "/");
    let Some(raw_prefix) = prefix else {
        return normalized_path;
    };

    let normalized_prefix = raw_prefix.replace('\\', "/");
    let trimmed = normalized_prefix.trim_matches('/');

    if trimmed.is_empty() {
        normalized_path
    } else {
        format!("{trimmed}/{normalized_path}")
    }
}

fn escape_annotation_text(value: &str) -> String {
    value.replace('%', "%25").replace('\r', "%0D").replace('\n', "%0A")
}

fn escape_property(value: &str) -> String {
    escape_annotation_text(value).replace(':', "%3A").replace(',', "%2C")
}
