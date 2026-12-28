// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! JSON models retaining token, match, fact, diagnostic, and error details for browser tools.
use rspot_core::{
    Diagnostic, EvalError, FactInstance, IgnoreRules, Interner, MatchedStep, RuleMatch, SourceFile, SourcePlan, Span,
    TestOutcome, TestResult, TokenStream, extract_facts, lex_literals_ignoring, parse_source,
};

use crate::json::{array, map, object, span, string, value};

pub(crate) fn error(kind: &str, message: &str, location: Option<Span>) -> String {
    object([
        ("kind", string(kind)),
        ("message", string(message)),
        ("span", location.map_or_else(|| "null".into(), span)),
    ])
}

pub(crate) fn debug(
    operation: &str,
    plan: &SourcePlan,
    file: &SourceFile,
    interner: &Interner,
) -> Result<String, Vec<EvalError>> {
    match operation {
        "parse" => {
            let report = parse_source(plan, file)?;
            Ok(object([
                ("stream", stream(&report.stream, plan, file)),
                (
                    "matches",
                    array(report.matches.iter().map(|entry| matched(entry, interner))),
                ),
            ]))
        }
        "inspect" => Ok(array(extract_facts(plan, file)?.iter().map(fact))),
        _ => {
            let tokens = lex_literals_ignoring(
                file.text(),
                &plan.tokens,
                IgnoreRules {
                    comments: &plan.comments,
                    strings: &plan.strings,
                    interpolations: &plan.interpolations,
                },
            );
            Ok(stream(&tokens, plan, file))
        }
    }
}

fn stream(stream: &TokenStream, plan: &SourcePlan, file: &SourceFile) -> String {
    object([
        (
            "tokens",
            array(stream.tokens().iter().map(|token| {
                object([
                    ("id", token.id.0.to_string()),
                    ("span", span(token.span)),
                    ("text", string(token.span.slice(file.text()))),
                ])
            })),
        ),
        ("unknown", array(stream.unknown_spans().iter().copied().map(span))),
        (
            "definitions",
            array(plan.tokens.iter().map(|def| {
                object([
                    ("id", def.id.0.to_string()),
                    ("pattern", string(&format!("{:?}", def.pattern))),
                ])
            })),
        ),
    ])
}

fn matched(entry: &RuleMatch, interner: &Interner) -> String {
    object([
        ("ruleId", string(interner.resolve(entry.rule_id))),
        ("severity", string(&entry.severity.to_string().to_lowercase())),
        ("span", span(entry.span)),
        (
            "captures",
            map(entry
                .captures
                .iter()
                .map(|(key, location)| (key.clone(), span(*location)))),
        ),
        ("steps", array(entry.steps.iter().map(step))),
    ])
}

fn step(step: &MatchedStep) -> String {
    match step {
        MatchedStep::Token {
            token_id,
            span: location,
        } => object([
            ("kind", string("token")),
            ("id", token_id.0.to_string()),
            ("span", span(*location)),
        ]),
        MatchedStep::Skipped {
            token_count,
            span: location,
        } => object([
            ("kind", string("skip")),
            ("tokenCount", token_count.to_string()),
            ("span", span(*location)),
        ]),
    }
}

fn fact(entry: &FactInstance) -> String {
    object([
        ("name", string(&entry.fact_name)),
        ("path", string(&entry.file_path)),
        ("dir", string(&entry.file_dir)),
        ("fileName", string(&entry.file_name)),
        ("ext", string(&entry.file_ext)),
        ("line", entry.line.to_string()),
        ("span", span(entry.span)),
        (
            "fields",
            map(entry.fields.iter().map(|(key, entry)| (key.clone(), value(entry)))),
        ),
    ])
}

pub(crate) fn diagnostic(entry: &Diagnostic, file: &SourceFile, interner: &Interner) -> String {
    let start = file.position(entry.span.start);
    let end = file.position(entry.span.end);
    object([
        ("ruleId", string(interner.resolve(entry.rule_id))),
        ("severity", string(&entry.severity.to_string().to_lowercase())),
        ("path", string(file.path())),
        ("span", span(entry.span)),
        ("startLine", start.line.to_string()),
        ("startColumn", start.column.to_string()),
        ("endLine", end.line.to_string()),
        ("endColumn", end.column.to_string()),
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
