// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! JSON serialization for compiled definition plans and cross-source evaluation steps.
use rspot_core::{
    CommentSpec, CompiledDefine, CompiledFileSet, CrossEvalPlan, CrossEvalStep, DefineExpansion, DerivedJoinKind,
    DerivedRule, FactDef, GroupRule, Interner, JoinKind, JoinRule, PatternDeclAst, QueryRule, RequireAnyRule,
    SourcePlan, format_expr_ast, format_pattern_decl,
};

use super::{format_exemption, opt_string, optional_template, relation_label, severity_label};
use crate::engine::ImportEntry;
use crate::json::{array, object, string};

pub(crate) struct PlanReport<'a> {
    pub imports: &'a [ImportEntry],
    pub defines: &'a [CompiledDefine],
    pub file_sets: &'a [CompiledFileSet],
    pub patterns: &'a [PatternDeclAst],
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
        ("patterns", plan_patterns(report.patterns)),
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

fn plan_patterns(patterns: &[PatternDeclAst]) -> String {
    array(patterns.iter().map(|decl| {
        object([
            ("name", string(&decl.name)),
            ("body", string(&format_pattern_decl(decl))),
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
            ("originalPretty", string(&entry.original_pretty)),
            ("expandedPretty", string(&entry.expanded_pretty)),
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
        } => describe_fact_field_step(source, fact, &plans[*source_index].facts[*fact_index], *field_index),
        CrossEvalStep::Derive(idx) => describe_derive_step(&derives[*idx]),
    }
}

fn describe_fact_field_step(
    source: &str,
    fact: &str,
    fact_def: &FactDef,
    field_index: usize,
) -> (&'static str, String, CrossStepDetail) {
    let field = &fact_def.deferred_computed[field_index].name;
    let detail = CrossStepDetail {
        on: "[]".to_string(),
        max_depth: "null".to_string(),
        has_filter: false,
        reason: "Computes a field that references other facts before dependent rules run.".to_string(),
    };
    ("computed", format!("{source}.{fact}.{field}"), detail)
}

fn describe_derive_step(rule: &DerivedRule) -> (&'static str, String, CrossStepDetail) {
    let on_pairs = rule.on.iter().map(|pair| format!("{} == {}", pair.left, pair.right));
    let (label, reason) = match rule.kind {
        DerivedJoinKind::Transitive => describe_transitive_derive(rule),
        DerivedJoinKind::Union => describe_union_derive(rule),
        DerivedJoinKind::Inner | DerivedJoinKind::Left => describe_join_derive(rule),
    };

    let detail = CrossStepDetail {
        on: array(on_pairs.map(|pair| string(&pair))),
        max_depth: rule.max_depth.map_or_else(|| "null".into(), |d| d.to_string()),
        has_filter: rule.filter.is_some(),
        reason,
    };

    ("derive", label, detail)
}

fn describe_transitive_derive(rule: &DerivedRule) -> (String, String) {
    let limit = rule
        .max_depth
        .map_or_else(String::new, |depth| format!(" max depth {depth}"));

    let reason = rule.max_depth.map_or_else(
        || "Follows linked facts transitively (cycle-safe) so rules can query reachability.".to_string(),
        |depth| format!("Follows linked facts up to {depth} hop(s) so rules can query reachability."),
    );

    let label = format!(
        "{}.{} from {}.{} transitive as {}{limit}",
        rule.output_source, rule.output_fact, rule.left_source, rule.left_fact, rule.alias
    );

    (label, reason)
}

fn describe_union_derive(rule: &DerivedRule) -> (String, String) {
    let others: Vec<String> = rule
        .unions
        .iter()
        .map(|(src, fact)| format!("union {src}.{fact}"))
        .collect();

    let label = format!(
        "{}.{} from {}.{} {}",
        rule.output_source,
        rule.output_fact,
        rule.left_source,
        rule.left_fact,
        others.join(" ")
    );

    let reason = "Combines facts with matching fields from all input sources without deduplication.".to_string();

    (label, reason)
}

fn describe_join_derive(rule: &DerivedRule) -> (String, String) {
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

    let label = format!(
        "{}.{} from {}.{} {join} {}.{} as {}",
        rule.output_source,
        rule.output_fact,
        rule.left_source,
        rule.left_fact,
        rule.right_source,
        rule.right_fact,
        rule.alias
    );

    (label, reason)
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

    let fix_text = rule.fix.as_ref().map(rspot_core::FixSpec::display_text);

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
        ("fix", opt_string(fix_text.as_deref())),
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
