// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! JSON models retaining token, match, fact, plan, trace, diagnostic, and error details for browser tools.
use std::collections::BTreeMap;

use rspot_core::{
    CommentSpec, CompiledDefine, CompiledFileSet, CrossEvalPlan, CrossEvalStep, DefineExpansion, DerivedJoinKind,
    DerivedRule, Diagnostic, EvalError, FactDef, FactInstance, GroupRule, GroupTrace, IgnoreRules, Interner,
    JoinExemption, JoinKind, JoinRelation, JoinRule, JoinTrace, MatchedStep, MessageTemplate, QueryRule,
    RequireAnyRule, Severity, SkippedKind, SkippedSpan, SourceFile, SourcePlan, SourceTable, Span,
    SuppressedDiagnostic, TestOutcome, TestResult, TokenStream, TracedFactMatch, TracedRuleMatch, UniqueBucket,
    extract_facts, format_expr_ast, lex_literals_with_skipped, parse_source_trace,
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

pub(crate) struct PlanReport<'a> {
    pub imports: &'a [ImportEntry],
    pub defines: &'a [CompiledDefine],
    pub file_sets: &'a [CompiledFileSet],
    pub expansions: &'a [DefineExpansion],
    pub plans: &'a [SourcePlan],
    pub derives: &'a [DerivedRule],
    pub cross_plan: &'a CrossEvalPlan,
    pub joins: &'a [JoinRule],
    pub groups: &'a [GroupRule],
    pub queries: &'a [QueryRule],
    pub require_any: &'a [RequireAnyRule],
    pub interner: &'a Interner,
}

pub(crate) fn plan(report: &PlanReport<'_>) -> String {
    object([
        ("imports", plan_imports(report.imports)),
        ("defines", plan_defines(report.defines)),
        ("fileSets", plan_file_sets(report.file_sets)),
        ("expansions", plan_expansions(report.expansions)),
        ("sources", plan_sources(report.plans, report.interner)),
        (
            "crossPlan",
            plan_cross_steps(report.cross_plan, report.plans, report.derives),
        ),
        ("uniqueRules", plan_unique_rules(report.plans, report.interner)),
        ("joins", plan_joins(report.joins, report.interner)),
        ("groups", plan_groups(report.groups, report.interner)),
        ("queries", plan_queries(report.queries, report.interner)),
        ("requireAny", plan_require_any(report.require_any, report.interner)),
    ])
}

fn opt_string(text: Option<&str>) -> String {
    text.map_or_else(|| "null".into(), string)
}

fn plan_defines(defines: &[CompiledDefine]) -> String {
    array(defines.iter().map(|def| {
        object([
            ("name", string(&def.name)),
            ("params", array(def.params.iter().map(|param| string(param)))),
            ("body", string(&format_expr_ast(&def.body))),
        ])
    }))
}

fn plan_file_sets(file_sets: &[CompiledFileSet]) -> String {
    array(file_sets.iter().map(|file_set| {
        object([
            ("name", string(&file_set.name)),
            ("includes", array(file_set.includes.iter().map(|glob| string(glob)))),
            ("excludes", array(file_set.excludes.iter().map(|glob| string(glob)))),
        ])
    }))
}

fn plan_expansions(expansions: &[DefineExpansion]) -> String {
    array(expansions.iter().map(|entry| {
        object([
            ("kind", string(&entry.kind)),
            ("owner", string(&entry.owner)),
            ("source", opt_string(entry.source.as_deref())),
            ("field", opt_string(entry.field.as_deref())),
            ("original", string(&entry.original)),
            ("expanded", string(&entry.expanded)),
        ])
    }))
}

fn plan_imports(imports: &[ImportEntry]) -> String {
    array(imports.iter().map(|entry| {
        object([
            ("path", string(&entry.path)),
            ("imports", array(entry.imports.iter().map(|target| string(target)))),
        ])
    }))
}

fn plan_sources(plans: &[SourcePlan], interner: &Interner) -> String {
    array(plans.iter().map(|item| {
        let ignored = object([
            ("comments", array(comment_markers(item).into_iter().map(|m| string(&m)))),
            ("strings", array(string_markers(item).into_iter().map(|m| string(&m)))),
            ("interpolations", item.interpolations.len().to_string()),
        ]);
        let mut rules: Vec<String> = item.rules.iter().map(|rule| plan_forbid_rule(rule, interner)).collect();
        rules.extend(item.fact_rules.iter().map(|rule| plan_fact_rule(rule, interner)));
        let internal = object([
            ("tokens", item.tokens.len().to_string()),
            ("patterns", item.patterns.len().to_string()),
        ]);
        object([
            ("name", string(interner.resolve(item.name))),
            ("fileSet", opt_string(item.file_set.as_deref())),
            ("includes", array(item.includes.iter().map(|glob| string(glob)))),
            ("excludes", array(item.excludes.iter().map(|glob| string(glob)))),
            ("presets", array(item.presets.iter().map(|name| string(name)))),
            ("ignored", ignored),
            ("facts", array(item.facts.iter().map(plan_fact))),
            ("rules", array(rules)),
            ("internal", internal),
        ])
    }))
}

fn plan_unique_rules(plans: &[SourcePlan], interner: &Interner) -> String {
    array(plans.iter().flat_map(|item| {
        let source_name = interner.resolve(item.name);
        item.unique_rules.iter().map(move |rule| {
            object([
                ("ruleId", string(interner.resolve(rule.id))),
                ("severity", string(severity_label(rule.severity))),
                ("source", string(source_name)),
                ("fact", string(&rule.fact_name)),
                ("by", array(rule.keys.iter().map(|field| string(field)))),
                ("tags", array(rule.tags.iter().map(|tag| string(tag)))),
                ("excludes", array(rule.excludes.iter().map(|glob| string(glob)))),
                ("why", optional_template(rule.why.as_ref())),
            ])
        })
    }))
}

fn plan_cross_steps(cross_plan: &CrossEvalPlan, plans: &[SourcePlan], derives: &[DerivedRule]) -> String {
    array(cross_plan.steps.iter().enumerate().map(|(idx, step)| {
        let (kind, label, detail) = describe_cross_step(step, plans, derives);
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
            ("on", detail.on),
            ("maxDepth", detail.max_depth),
            ("hasFilter", detail.has_filter.to_string()),
            ("reason", string(&detail.reason)),
            ("dependencies", array(deps)),
        ])
    }))
}

fn plan_joins(joins: &[JoinRule], interner: &Interner) -> String {
    array(joins.iter().map(|rule| {
        let kind = match rule.kind {
            JoinKind::Require => "require",
            JoinKind::Forbid => "forbid",
        };
        let exemption_labels = rule.exemptions.iter().map(format_exemption);
        object([
            ("ruleId", string(interner.resolve(rule.id))),
            ("severity", string(severity_label(rule.severity))),
            ("kind", string(kind)),
            ("relation", string(relation_label(rule.relation))),
            ("left", string(&format!("{}.{}", rule.left_source, rule.left_fact))),
            ("right", string(&format!("{}.{}", rule.right_source, rule.right_fact))),
            ("on", array(rule.on.iter().map(|field| string(field)))),
            ("exemptions", rule.exemptions.len().to_string()),
            ("exemptionLabels", array(exemption_labels.map(|label| string(&label)))),
            ("tags", array(rule.tags.iter().map(|tag| string(tag)))),
            ("why", optional_template(rule.why.as_ref())),
        ])
    }))
}

fn plan_groups(groups: &[GroupRule], interner: &Interner) -> String {
    array(groups.iter().map(|rule| {
        object([
            ("ruleId", string(interner.resolve(rule.id))),
            ("severity", string(severity_label(rule.severity))),
            (
                "target",
                string(&format!("{}.{}", rule.target_source, rule.target_fact)),
            ),
            ("by", array(rule.by.iter().map(|field| string(field)))),
            ("counts", array(rule.counts.iter().map(|entry| string(&entry.key)))),
            ("tags", array(rule.tags.iter().map(|tag| string(tag)))),
            ("why", optional_template(rule.why.as_ref())),
        ])
    }))
}

fn plan_queries(queries: &[QueryRule], interner: &Interner) -> String {
    array(queries.iter().map(|rule| {
        object([
            ("ruleId", string(interner.resolve(rule.id))),
            ("severity", string(severity_label(rule.severity))),
            ("var", string(&rule.var)),
            ("target", string(&format!("{}.{}", rule.source, rule.fact))),
            ("hasFilter", rule.filter.is_some().to_string()),
            ("tags", array(rule.tags.iter().map(|tag| string(tag)))),
            ("why", optional_template(rule.why.as_ref())),
        ])
    }))
}

fn plan_require_any(require_any: &[RequireAnyRule], interner: &Interner) -> String {
    array(require_any.iter().map(|rule| {
        object([
            ("ruleId", string(interner.resolve(rule.id))),
            ("severity", string(severity_label(rule.severity))),
            ("target", string(&format!("{}.{}", rule.source, rule.fact))),
            ("tags", array(rule.tags.iter().map(|tag| string(tag)))),
            ("why", optional_template(rule.why.as_ref())),
        ])
    }))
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

struct CrossStepDetail {
    on: String,
    max_depth: String,
    has_filter: bool,
    reason: String,
}

fn describe_cross_step(
    step: &CrossEvalStep,
    plans: &[SourcePlan],
    derives: &[DerivedRule],
) -> (&'static str, String, CrossStepDetail) {
    match step {
        CrossEvalStep::FactField {
            source,
            fact,
            source_index,
            fact_index,
            field_index,
        } => {
            let field = &plans[*source_index].facts[*fact_index].deferred_computed[*field_index].name;
            let detail = CrossStepDetail {
                on: "[]".to_string(),
                max_depth: "null".to_string(),
                has_filter: false,
                reason: "Computes a field that references other facts before dependent rules run.".to_string(),
            };
            ("computed", format!("{source}.{fact}.{field}"), detail)
        }
        CrossEvalStep::Derive(idx) => {
            let rule = &derives[*idx];
            let on_pairs = rule.on.iter().map(|pair| format!("{} == {}", pair.left, pair.right));
            let (label, reason) = match rule.kind {
                DerivedJoinKind::Transitive => {
                    let limit = rule
                        .max_depth
                        .map_or_else(String::new, |depth| format!(" max depth {depth}"));
                    let reason = match rule.max_depth {
                        Some(depth) => {
                            format!("Follows linked facts up to {depth} hop(s) so rules can query reachability.")
                        }
                        None => "Follows linked facts transitively (cycle-safe) so rules can query reachability."
                            .to_string(),
                    };
                    (
                        format!(
                            "{}.{} from {}.{} transitive as {}{limit}",
                            rule.output_source, rule.output_fact, rule.left_source, rule.left_fact, rule.alias
                        ),
                        reason,
                    )
                }
                DerivedJoinKind::Union => {
                    let others: Vec<String> = rule
                        .unions
                        .iter()
                        .map(|(src, fact)| format!("union {src}.{fact}"))
                        .collect();
                    (
                        format!(
                            "{}.{} from {}.{} {}",
                            rule.output_source,
                            rule.output_fact,
                            rule.left_source,
                            rule.left_fact,
                            others.join(" ")
                        ),
                        "Combines facts with matching fields from all input sources without deduplication.".to_string(),
                    )
                }
                DerivedJoinKind::Inner | DerivedJoinKind::Left => {
                    let (join, reason) = if rule.kind == DerivedJoinKind::Left {
                        (
                            "left join",
                            "Keeps every left fact and attaches matching right facts when present.".to_string(),
                        )
                    } else {
                        (
                            "join",
                            "Joins matching facts into a derived fact before downstream rules run.".to_string(),
                        )
                    };
                    (
                        format!(
                            "{}.{} from {}.{} {join} {}.{} as {}",
                            rule.output_source,
                            rule.output_fact,
                            rule.left_source,
                            rule.left_fact,
                            rule.right_source,
                            rule.right_fact,
                            rule.alias
                        ),
                        reason,
                    )
                }
            };
            let detail = CrossStepDetail {
                on: array(on_pairs.map(|pair| string(&pair))),
                max_depth: rule.max_depth.map_or_else(|| "null".into(), |d| d.to_string()),
                has_filter: rule.filter.is_some(),
                reason,
            };
            ("derive", label, detail)
        }
    }
}

fn comment_markers(plan: &SourcePlan) -> Vec<String> {
    plan.comments
        .iter()
        .map(|spec| match spec {
            CommentSpec::Line { prefix } => prefix.clone(),
            CommentSpec::Block { start, end } => format!("{start}...{end}"),
        })
        .collect()
}

fn string_markers(plan: &SourcePlan) -> Vec<String> {
    plan.strings
        .iter()
        .map(|spec| {
            if spec.start == spec.end {
                spec.start.clone()
            } else {
                format!("{}...{}", spec.start, spec.end)
            }
        })
        .collect()
}

fn plan_fact(fact: &FactDef) -> String {
    object([
        ("name", string(&fact.name)),
        ("fields", array(fact.fields.iter().map(|field| string(field)))),
        ("computed", array(fact.computed.iter().map(|field| string(&field.name)))),
        (
            "deferred",
            array(fact.deferred_computed.iter().map(|field| string(&field.name))),
        ),
        ("perFile", fact.per_file.to_string()),
    ])
}

fn plan_forbid_rule(rule: &rspot_core::ForbidRule, interner: &Interner) -> String {
    let mut detail = "forbid pattern".to_string();
    if rule.filter.is_some() {
        detail.push_str(" (where)");
    }
    if let Some(capture) = &rule.report {
        detail.push_str(&format!(" · report {capture}"));
    }
    object([
        ("id", string(interner.resolve(rule.id))),
        ("severity", string(severity_label(rule.severity))),
        ("kind", string("forbid")),
        ("detail", string(&detail)),
        ("hasFilter", rule.filter.is_some().to_string()),
        ("deferred", "false".to_string()),
        ("tags", array(rule.tags.iter().map(|tag| string(tag)))),
        ("excludes", array(rule.excludes.iter().map(|glob| string(glob)))),
        ("why", optional_template(rule.why.as_ref())),
    ])
}

fn plan_fact_rule(rule: &rspot_core::FactRule, interner: &Interner) -> String {
    let filter = if rule.filter.is_some() { " (where)" } else { "" };
    let detail = format!("for each {} in {}{filter}", rule.var, rule.fact_name);
    object([
        ("id", string(interner.resolve(rule.id))),
        ("severity", string(severity_label(rule.severity))),
        ("kind", string("for each")),
        ("detail", string(&detail)),
        ("hasFilter", rule.filter.is_some().to_string()),
        ("deferred", rule.deferred.to_string()),
        ("tags", array(rule.tags.iter().map(|tag| string(tag)))),
        ("excludes", array(rule.excludes.iter().map(|glob| string(glob)))),
        ("why", optional_template(rule.why.as_ref())),
    ])
}

fn severity_label(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warn => "warn",
        Severity::Info => "info",
    }
}

fn optional_template(template: Option<&MessageTemplate>) -> String {
    template.map_or_else(|| "null".into(), |item| string(&item.display_text()))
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
        JoinExemption::Condition(_) => "unless condition holds".to_string(),
        JoinExemption::Related {
            relation,
            source,
            fact,
            on,
        } => {
            let key = if on.is_empty() {
                String::new()
            } else {
                format!(" on ({})", on.join(", "))
            };
            format!("unless {} {source}.{fact}{key}", relation_label(*relation))
        }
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
