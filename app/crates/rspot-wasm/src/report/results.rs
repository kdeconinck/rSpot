// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! JSON serialization for diagnostics, suppressed findings, test results, and errors.
use rspot_core::{Diagnostic, Interner, SourceFile, SourceTable, Span, SuppressedDiagnostic, TestOutcome, TestResult};

use crate::json::{object, span, string};

pub(crate) fn error(kind: &str, message: &str, location: Option<Span>) -> String {
    object([
        ("kind", string(kind)),
        ("message", string(message)),
        ("span", location.map_or_else(|| "null".into(), span)),
    ])
}

pub(crate) fn suppressed(entry: &SuppressedDiagnostic, file: &SourceFile, interner: &Interner) -> String {
    let mut sources = SourceTable::new();
    sources.add(file.path(), file.text());
    let mut diag = entry.diagnostic.clone();
    if let Some(loc) = &mut diag.location {
        loc.source = rspot_core::SourceId(0);
    }
    object([
        ("diagnostic", diagnostic(&diag, &sources, interner)),
        ("directiveLine", entry.suppression.line.to_string()),
        (
            "reason",
            entry
                .suppression
                .reason
                .as_deref()
                .map_or_else(|| "null".into(), string),
        ),
    ])
}

pub(crate) fn diagnostic(entry: &Diagnostic, sources: &SourceTable, interner: &Interner) -> String {
    let (path, span_json, start_line, start_col, end_line, end_col) = match entry.location {
        Some(loc) => {
            let file = sources.get(loc.source);
            let start = file.position(loc.span.start);
            let end = file.position(loc.span.end);
            (
                string(file.path()),
                span(loc.span),
                start.line.to_string(),
                start.column.to_string(),
                end.line.to_string(),
                end.column.to_string(),
            )
        }
        None => (
            "null".into(),
            "null".into(),
            "null".into(),
            "null".into(),
            "null".into(),
            "null".into(),
        ),
    };
    object([
        ("ruleId", string(interner.resolve(entry.rule_id))),
        ("severity", string(&entry.severity.to_string().to_lowercase())),
        ("path", path),
        ("span", span_json),
        ("startLine", start_line),
        ("startColumn", start_col),
        ("endLine", end_line),
        ("endColumn", end_col),
        ("message", string(&entry.message)),
        ("why", entry.why.as_deref().map_or_else(|| "null".into(), string)),
    ])
}

pub(crate) fn test(entry: &TestResult) -> String {
    object([
        ("name", string(&entry.name)),
        ("passed", entry.is_passed().to_string()),
        (
            "failure",
            match &entry.outcome {
                TestOutcome::Passed => "null".into(),
                TestOutcome::Failed(failure) => string(&failure.to_string()),
            },
        ),
    ])
}
