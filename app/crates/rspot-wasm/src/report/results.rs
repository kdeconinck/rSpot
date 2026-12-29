// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! JSON serialization for diagnostics, suppressed findings, test results, and errors.
use rspot_core::{Diagnostic, Interner, SourceTable, Span, SuppressedDiagnostic, TestOutcome, TestResult};

use super::severity_label;
use crate::json::{object, span, string};

pub(crate) fn error(kind: &str, message: &str, location: Option<Span>) -> String {
    object([
        ("kind", string(kind)),
        ("message", string(message)),
        ("span", location.map_or_else(|| "null".into(), span)),
    ])
}

pub(crate) fn suppressed(entry: &SuppressedDiagnostic, sources: &SourceTable, interner: &Interner) -> String {
    object([
        ("diagnostic", diagnostic(&entry.diagnostic, sources, interner)),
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

    let fix_json = entry.fix.as_ref().map_or_else(
        || "null".into(),
        |edit| object([("span", span(edit.span)), ("replacement", string(&edit.replacement))]),
    );

    object([
        ("ruleId", string(interner.resolve(entry.rule_id))),
        ("severity", string(severity_label(entry.severity))),
        ("path", path),
        ("span", span_json),
        ("startLine", start_line),
        ("startColumn", start_col),
        ("endLine", end_line),
        ("endColumn", end_col),
        ("message", string(&entry.message)),
        ("why", entry.why.as_deref().map_or_else(|| "null".into(), string)),
        ("fix", fix_json),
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
