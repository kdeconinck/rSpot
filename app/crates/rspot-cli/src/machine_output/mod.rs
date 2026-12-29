// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Deterministic analysis reports without terminal formatting.
mod github;
mod html;
mod json;
mod sarif;

#[cfg(test)]
mod snippet_tests;
#[cfg(test)]
mod tests;

use rspot_core::{Diagnostic, Interner, Severity, SourceTable};

pub use github::format_github;
pub use html::format_html;
use json::{array, object, string};
pub use sarif::format_sarif;

/// Optional source content included in analysis reports.
#[derive(Debug, Clone, Copy, Default)]
pub struct ReportOptions {
    /// Includes matched source text and nearby lines in SARIF and HTML reports.
    pub show_snippets: bool,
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
pub fn format_json(diagnostics: &[Diagnostic], sources: &SourceTable, interner: &Interner) -> String {
    let summary = object(&[
        ("files", sources.len().to_string()),
        ("errors", count(diagnostics, Severity::Error)),
        ("warnings", count(diagnostics, Severity::Warn)),
        ("info", count(diagnostics, Severity::Info)),
    ]);
    object(&[
        ("version", "1".into()),
        (
            "diagnostics",
            array(diagnostics.iter().map(|d| diagnostic_json(d, sources, interner))),
        ),
        ("summary", summary),
    ])
}

fn count(diagnostics: &[Diagnostic], severity: Severity) -> String {
    diagnostics
        .iter()
        .filter(|d| d.severity == severity)
        .count()
        .to_string()
}

fn diagnostic_json(diagnostic: &Diagnostic, sources: &SourceTable, interner: &Interner) -> String {
    let file = sources.get(diagnostic.source);
    let start = file.position(diagnostic.span.start);
    let end = file.position(diagnostic.span.end);
    object(&[
        ("ruleId", string(interner.resolve(diagnostic.rule_id))),
        (
            "severity",
            string(match diagnostic.severity {
                Severity::Info => "info",
                severity => level(severity),
            }),
        ),
        ("path", string(file.path())),
        (
            "span",
            object(&[
                ("start", diagnostic.span.start.to_string()),
                ("end", diagnostic.span.end.to_string()),
            ]),
        ),
        ("startLine", start.line.to_string()),
        ("startColumn", start.column.to_string()),
        ("endLine", end.line.to_string()),
        ("endColumn", end.column.to_string()),
        ("message", string(&diagnostic.message)),
        (
            "why",
            diagnostic.why.as_deref().map(string).unwrap_or_else(|| "null".into()),
        ),
    ])
}

fn level(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warn => "warning",
        Severity::Info => "note",
    }
}
