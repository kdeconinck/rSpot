// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Deterministic analysis reports without terminal formatting.
mod github;
mod html;
pub(crate) mod json;
mod sarif;

#[cfg(test)]
mod snippet_tests;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use rspot_core::{Diagnostic, Interner, Severity, SourceTable, Symbol};

pub use github::format_github;
pub use html::format_html;
use json::{array, object, string};
pub use sarif::format_sarif;

/// Optional source content and rule metadata included in analysis reports.
#[derive(Debug, Clone, Copy, Default)]
pub struct ReportOptions<'a> {
    /// Includes matched source text and nearby lines in SARIF and HTML reports.
    pub show_snippets: bool,
    /// Includes fix availability metadata in JSON, SARIF, and HTML reports.
    pub include_fixes: bool,
    /// Optional rule-tag lookup keyed by interned rule identifier for SARIF and HTML reports.
    pub rule_tags: Option<&'a BTreeMap<Symbol, Vec<String>>>,
    /// Optional serialized per-rule playground bundles embedded into the HTML report.
    pub playground_bundles: Option<&'a str>,
}

/// Supported analysis report formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    /// Human-readable findings and summary.
    Text,
    /// rSpot diagnostics with byte spans and character positions.
    Json,
    /// SARIF 2.1.0 results for CI and editor integration.
    Sarif,
    /// Self-contained dashboard with local SARIF imports.
    Html,
    /// GitHub Actions workflow command annotations with a plain summary.
    Github,
}

impl OutputFormat {
    /// Parses the format option, defaulting to text.
    pub fn parse(value: Option<&str>) -> Result<Self, String> {
        match value {
            None | Some("text") => Ok(Self::Text),
            Some("json") => Ok(Self::Json),
            Some("sarif") => Ok(Self::Sarif),
            Some("html") => Ok(Self::Html),
            Some("github") => Ok(Self::Github),
            Some(other) => Err(format!(
                "Invalid value for '--format': '{other}'. Expected 'text', 'json', 'sarif', 'html', or 'github'."
            )),
        }
    }
}

/// Renders a versioned JSON report with deterministic diagnostics and summary counts.
#[cfg(test)]
pub fn format_json(diagnostics: &[Diagnostic], sources: &SourceTable, interner: &Interner) -> String {
    format_json_with_fixes(diagnostics, sources, interner, true)
}

/// Renders a versioned JSON report, optionally including autofix edit payloads.
pub fn format_json_with_fixes(
    diagnostics: &[Diagnostic],
    sources: &SourceTable,
    interner: &Interner,
    include_fixes: bool,
) -> String {
    let mut errors = 0usize;
    let mut warnings = 0usize;
    let mut info = 0usize;

    for diagnostic in diagnostics {
        match diagnostic.severity {
            Severity::Error => errors += 1,
            Severity::Warn => warnings += 1,
            Severity::Info => info += 1,
        }
    }

    let summary = object(&[
        ("files", sources.len().to_string()),
        ("errors", errors.to_string()),
        ("warnings", warnings.to_string()),
        ("info", info.to_string()),
    ]);

    object(&[
        ("version", "1".into()),
        (
            "diagnostics",
            array(
                diagnostics
                    .iter()
                    .map(|d| diagnostic_json(d, sources, interner, include_fixes)),
            ),
        ),
        ("summary", summary),
    ])
}

fn diagnostic_json(diagnostic: &Diagnostic, sources: &SourceTable, interner: &Interner, include_fixes: bool) -> String {
    let (path, span, start_line, start_col, end_line, end_col) = location_json_fields(diagnostic, sources);
    let severity = match diagnostic.severity {
        Severity::Info => "info",
        severity => level(severity),
    };

    let mut fields = vec![
        ("ruleId", string(interner.resolve(diagnostic.rule_id))),
        ("severity", string(severity)),
        ("path", path),
        ("span", span),
        ("startLine", start_line),
        ("startColumn", start_col),
        ("endLine", end_line),
        ("endColumn", end_col),
        ("message", string(&diagnostic.message)),
        (
            "why",
            diagnostic.why.as_deref().map(string).unwrap_or_else(|| "null".into()),
        ),
    ];

    if include_fixes && let Some(edit) = &diagnostic.fix {
        let fix_json = object(&[
            (
                "span",
                object(&[
                    ("start", edit.span.start.to_string()),
                    ("end", edit.span.end.to_string()),
                ]),
            ),
            ("replacement", string(&edit.replacement)),
        ]);

        fields.push(("fix", fix_json));
    }

    object(&fields)
}

fn location_json_fields(
    diagnostic: &Diagnostic,
    sources: &SourceTable,
) -> (String, String, String, String, String, String) {
    let Some(loc) = diagnostic.location else {
        return (
            "null".into(),
            "null".into(),
            "null".into(),
            "null".into(),
            "null".into(),
            "null".into(),
        );
    };

    let file = sources.get(loc.source);
    let start = file.position(loc.span.start);
    let end = file.position(loc.span.end);
    (
        string(file.path()),
        object(&[("start", loc.span.start.to_string()), ("end", loc.span.end.to_string())]),
        start.line.to_string(),
        start.column.to_string(),
        end.line.to_string(),
        end.column.to_string(),
    )
}

fn level(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warn => "warning",
        Severity::Info => "note",
    }
}
