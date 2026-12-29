// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! JSON models retaining token, match, fact, plan, trace, diagnostic, and error details for browser tools.
use std::collections::BTreeMap;

use rspot_core::{
    CrossEvalPlan, CrossEvalStep, DerivedJoinKind, DerivedRule, Diagnostic, EvalError, FactInstance, GroupRule,
    GroupTrace, IgnoreRules, Interner, JoinExemption, JoinKind, JoinRelation, JoinRule, JoinTrace, MatchedStep,
    QueryRule, SkippedKind, SkippedSpan, SourceFile, SourcePlan, Span, SuppressedDiagnostic, TestOutcome, TestResult,
    TokenStream, TracedFactMatch, TracedRuleMatch, UniqueBucket, extract_facts, lex_literals_with_skipped,
    parse_source_trace,
};

use crate::engine::ImportEntry;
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
        "inspect" => Ok(array(extract_facts(plan, file)?.iter().map(fact))),
        _ => {
            let (tokens, skipped) = lex_literals_with_skipped(
                file.text(),
                &plan.tokens,
                IgnoreRules {
                    comments: &plan.comments,
                    strings: &plan.strings,
                    interpolations: &plan.interpolations,
                },
            );
            Ok(stream(&tokens, &skipped, plan, file))
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn plan(
    imports: &[ImportEntry],
    plans: &[SourcePlan],
    derives: &[DerivedRule],
    cross_plan: &CrossEvalPlan,
    joins: &[JoinRule],
    groups: &[GroupRule],
    queries: &[QueryRule],
    interner: &Interner,
) -> String {
    let import_rows = imports.iter().map(|entry| {
        object([
            ("path", string(&entry.path)),
            ("imports", array(entry.imports.iter().map(|target| string(target)))),
        ])
    });
    let source_rows = plans.iter().map(|item| {
        object([
            ("name", string(interner.resolve(item.name))),
            ("includes", array(item.includes.iter().map(|glob| string(glob)))),
            ("excludes", array(item.excludes.iter().map(|glob| string(glob)))),
            ("presets", array(item.presets.iter().map(|name| string(name)))),
            ("comments", item.comments.len().to_string()),
            ("strings", item.strings.len().to_string()),
            ("interpolations", item.interpolations.len().to_string()),
            ("tokens", item.tokens.len().to_string()),
            ("patterns", item.patterns.len().to_string()),
            ("facts", item.facts.len().to_string()),
            ("forbidRules", item.rules.len().to_string()),
            ("factRules", item.fact_rules.len().to_string()),
            ("uniqueRules", item.unique_rules.len().to_string()),
        ])
    });
    let cross_rows = cross_plan.steps.iter().enumerate().map(|(idx, step)| {
        let (kind, label) = describe_cross_step(step, plans, derives);
        let deps = cross_plan
            .dependencies
            .get(idx)
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .map(ToString::to_string);
        object([
            ("index", idx.to_string()),
            ("kind", string(kind)),
            ("label", string(&label)),
            ("dependencies", array(deps)),
        ])
    });
    let join_rows = joins.iter().map(|rule| {
        let kind = match rule.kind {
            JoinKind::Require => "require",
            JoinKind::Forbid => "forbid",
        };
        object([
            ("ruleId", string(interner.resolve(rule.id))),
            ("kind", string(kind)),
            ("relation", string(relation_label(rule.relation))),
            ("left", string(&format!("{}.{}", rule.left_source, rule.left_fact))),
            ("right", string(&format!("{}.{}", rule.right_source, rule.right_fact))),
            ("exemptions", rule.exemptions.len().to_string()),
        ])
    });
    let group_rows = groups.iter().map(|rule| {
        object([
            ("ruleId", string(interner.resolve(rule.id))),
            (
                "target",
                string(&format!("{}.{}", rule.target_source, rule.target_fact)),
            ),
            ("by", array(rule.by.iter().map(|field| string(field)))),
        ])
    });
    let query_rows = queries.iter().map(|rule| {
        object([
            ("ruleId", string(interner.resolve(rule.id))),
            ("var", string(&rule.var)),
            ("target", string(&format!("{}.{}", rule.source, rule.fact))),
        ])
    });
    object([
        ("imports", array(import_rows)),
        ("sources", array(source_rows)),
        ("crossPlan", array(cross_rows)),
        ("joins", array(join_rows)),
        ("groups", array(group_rows)),
        ("queries", array(query_rows)),
    ])
}

pub(crate) fn inspect_all(
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
    unique: &[UniqueBucket],
    groups: &[GroupTrace],
    joins: &[JoinTrace],
    join_rules: &[JoinRule],
    interner: &Interner,
) -> String {
    let source_rows = facts_by_source
        .iter()
        .map(|(name, items)| object([("source", string(name)), ("data", array(items.iter().map(fact)))]));
    let unique_rows = unique.iter().map(|bucket| {
        object([
            ("ruleId", string(interner.resolve(bucket.rule_id))),
            ("fact", string(&bucket.fact_name)),
            ("keyFields", array(bucket.key_fields.iter().map(|field| string(field)))),
            ("key", array(bucket.key.iter().map(|val| string(val)))),
            ("kept", fact(&bucket.kept)),
            ("duplicates", array(bucket.duplicates.iter().map(fact))),
        ])
    });
    let group_rows = groups.iter().map(|entry| {
        let secondary = entry
            .secondary_counts
            .iter()
            .map(|(name, count)| object([("target", string(name)), ("count", count.to_string())]));
        object([
            ("ruleId", string(interner.resolve(entry.rule_id))),
            (
                "target",
                string(&format!("{}.{}", entry.target_source, entry.target_fact)),
            ),
            ("by", array(entry.by.iter().map(|field| string(field)))),
            ("key", array(entry.key.iter().map(|val| string(val)))),
            ("count", entry.count.to_string()),
            ("secondaryCounts", array(secondary)),
            ("violated", entry.violated.to_string()),
            ("representative", fact(&entry.representative)),
        ])
    });
    let join_rows = joins.iter().zip(join_rules).map(|(trace, rule)| {
        let kind = match trace.kind {
            JoinKind::Require => "require",
            JoinKind::Forbid => "forbid",
        };
        let entries = trace.entries.iter().map(|entry| {
            let exempted = entry.exempted_by.map(|idx| format_exemption(&rule.exemptions[idx]));
            object([
                ("left", fact(&entry.left)),
                ("matched", entry.matched.to_string()),
                ("violated", entry.violated.to_string()),
                ("parent", entry.parent.as_ref().map_or_else(|| "null".into(), fact)),
                ("exemptedBy", exempted.as_deref().map_or_else(|| "null".into(), string)),
            ])
        });
        object([
            ("ruleId", string(interner.resolve(trace.rule_id))),
            ("kind", string(kind)),
            ("relation", string(relation_label(trace.relation))),
            ("left", string(&format!("{}.{}", trace.left_source, trace.left_fact))),
            ("right", string(&format!("{}.{}", trace.right_source, trace.right_fact))),
            ("entries", array(entries)),
        ])
    });

    object([
        ("facts", array(source_rows)),
        ("unique", array(unique_rows)),
        ("groups", array(group_rows)),
        ("joins", array(join_rows)),
    ])
}

pub(crate) fn suppressed(entry: &SuppressedDiagnostic, file: &SourceFile, interner: &Interner) -> String {
    object([
        ("diagnostic", diagnostic(&entry.diagnostic, file, interner)),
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

fn describe_cross_step(step: &CrossEvalStep, plans: &[SourcePlan], derives: &[DerivedRule]) -> (&'static str, String) {
    match step {
        CrossEvalStep::FactField {
            source,
            fact,
            source_index,
            fact_index,
            field_index,
        } => {
            let field = &plans[*source_index].facts[*fact_index].deferred_computed[*field_index].name;
            ("computed", format!("{source}.{fact}.{field}"))
        }
        CrossEvalStep::Derive(idx) => {
            let rule = &derives[*idx];
            let label = match rule.kind {
                DerivedJoinKind::Transitive => {
                    let limit = rule
                        .max_depth
                        .map_or_else(String::new, |depth| format!(" max depth {depth}"));
                    format!(
                        "{}.{} from {}.{} transitive as {}{limit}",
                        rule.output_source, rule.output_fact, rule.left_source, rule.left_fact, rule.alias
                    )
                }
                DerivedJoinKind::Inner | DerivedJoinKind::Left => {
                    let join = if rule.kind == DerivedJoinKind::Left {
                        "left join"
                    } else {
                        "join"
                    };
                    format!(
                        "{}.{} from {}.{} {join} {}.{} as {}",
                        rule.output_source,
                        rule.output_fact,
                        rule.left_source,
                        rule.left_fact,
                        rule.right_source,
                        rule.right_fact,
                        rule.alias
                    )
                }
            };
            ("derive", label)
        }
    }
}

fn relation_label(relation: JoinRelation) -> &'static str {
    match relation {
        JoinRelation::Matching => "matching",
        JoinRelation::Within => "within",
        JoinRelation::Before => "before",
        JoinRelation::After => "after",
        JoinRelation::SameLine => "same line as",
        JoinRelation::Adjacent => "adjacent to",
    }
}

fn format_exemption(exemption: &JoinExemption) -> String {
    match exemption {
        JoinExemption::Condition(_) => "unless condition".to_string(),
        JoinExemption::Related {
            relation, source, fact, ..
        } => format!("unless {} {source}.{fact}", relation_label(*relation)),
    }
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
        ("severity", string(&entry.severity.to_string().to_lowercase())),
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
                .map(|(key, location)| (key.clone(), span(*location)))),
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
