// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! JSON serialization for `tokenize`, `parse`, and `inspect` debug operations.
use rspot_core::{
    EvalError, IgnoreRules, Interner, MatchedStep, SkippedKind, SkippedSpan, SourceFile, SourcePlan, TokenStream,
    TracedFactMatch, TracedRuleMatch, extract_facts, lex_literals_with_skipped, parse_source_trace,
};

use super::inspect::fact;
use super::severity_label;
use crate::json::{array, map, object, span, string};

pub(crate) fn debug(
    operation: &str,
    plan: &SourcePlan,
    file: &SourceFile,
    interner: &Interner,
) -> Result<String, Vec<EvalError>> {
    match operation {
        "parse" => debug_parse(plan, file, interner),
        "inspect" => Ok(array(extract_facts(plan, file)?.iter().map(fact))),
        _ => Ok(debug_tokenize(plan, file)),
    }
}

fn debug_parse(plan: &SourcePlan, file: &SourceFile, interner: &Interner) -> Result<String, Vec<EvalError>> {
    let trace = parse_source_trace(plan, file)?;

    Ok(object([
        ("stream", stream(&trace.stream, &[], plan, file)),
        (
            "matches",
            array(trace.rules.iter().map(|entry| matched_rule(entry, interner))),
        ),
        ("factMatches", array(trace.facts.iter().map(matched_fact))),
    ]))
}

fn debug_tokenize(plan: &SourcePlan, file: &SourceFile) -> String {
    let (tokens, skipped) = lex_literals_with_skipped(
        file.text(),
        &plan.tokens,
        IgnoreRules {
            comments: &plan.comments,
            comment_exceptions: &plan.comment_exceptions,
            strings: &plan.strings,
            interpolations: &plan.interpolations,
        },
    );

    stream(&tokens, &skipped, plan, file)
}

fn stream(stream: &TokenStream, skipped: &[SkippedSpan], plan: &SourcePlan, file: &SourceFile) -> String {
    let ignored_rows = skipped.iter().map(|entry| {
        let kind = match entry.kind {
            SkippedKind::Comment => "comment",
            SkippedKind::String => "string",
            SkippedKind::Interpolation => "interpolation",
        };

        object([
            ("kind", string(kind)),
            ("span", span(entry.span)),
            ("text", string(entry.span.slice(file.text()))),
        ])
    });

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
        ("ignored", array(ignored_rows)),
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

fn matched_rule(entry: &TracedRuleMatch, interner: &Interner) -> String {
    object([
        ("ruleId", string(interner.resolve(entry.rule_id))),
        ("severity", string(severity_label(entry.severity))),
        ("span", span(entry.span)),
        ("outerSpan", span(entry.outer_span)),
        (
            "reportCapture",
            entry.report_capture.as_deref().map_or_else(|| "null".into(), string),
        ),
        (
            "wherePassed",
            entry
                .where_passed
                .map_or_else(|| "null".into(), |flag| flag.to_string()),
        ),
        ("isInner", entry.is_inner.to_string()),
        (
            "captures",
            map(entry
                .captures
                .iter()
                .map(|(key, location)| (key.as_str(), span(*location)))),
        ),
        ("steps", array(entry.steps.iter().map(step))),
    ])
}

fn matched_fact(entry: &TracedFactMatch) -> String {
    object([
        ("factName", string(&entry.fact_name)),
        ("span", span(entry.span)),
        ("outerSpan", span(entry.outer_span)),
        ("isInner", entry.is_inner.to_string()),
        (
            "captures",
            map(entry
                .captures
                .iter()
                .map(|(key, location)| (key.as_str(), span(*location)))),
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
