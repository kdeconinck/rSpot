// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Tree-node builders and text formatters for `rspot plan`.
use rspot_ansi::{Color, Style};
use rspot_core::{
    CommentSpec, CrossEvalStep, DefineExpansion, DefineExpansionStep, DerivedJoinKind, DerivedRule, FactDef, FactRule,
    ForbidRule, GroupRule, JoinExemption, JoinKind, JoinRelation, JoinRule, MessageTemplate, QueryRule, RequireAnyRule,
    Severity, SourcePlan, UniqueRule,
};

use rspot_output::TreeNode;

use super::RenderCtx;
use crate::commands::style::{severity_style, severity_symbol};

const EXPANDS_TO_LABEL: &str = "expands to:";
const EXPAND_RESULT_LABEL: &str = "expand result:";

pub(super) fn attach_expansions<'a>(
    mut node: TreeNode,
    expansions: impl IntoIterator<Item = &'a DefineExpansion>,
    scope: Option<&str>,
    color: bool,
) -> TreeNode {
    let dim = Style::new().fg(Color::BrightBlack);

    for entry in expansions {
        let label_scope = entry.field.as_deref().or(scope);
        let original_label = match label_scope {
            Some(name) => format!("original ({name}):"),
            None => "original:".to_string(),
        };
        let label = format_expansion_block(&original_label, entry, &dim, color);

        node = node.child(TreeNode::new(label));
    }

    node
}

fn format_expansion_block(original_label: &str, entry: &DefineExpansion, dim: &Style, color: bool) -> String {
    let original = &entry.original_pretty;
    let expanded = &entry.expanded_pretty;
    let orig_multiline = original.contains('\n');
    let steps_multiline = entry.steps.len() != 1 || entry.steps[0].to_pretty.contains('\n');
    let expanded_multiline = expanded.contains('\n');

    if !orig_multiline && !steps_multiline && !expanded_multiline {
        let width = original_label
            .len()
            .max(EXPANDS_TO_LABEL.len())
            .max(EXPAND_RESULT_LABEL.len());
        let step = &entry.steps[0];
        let arrow = dim.paint("->", color);

        return [
            format!(
                "{}{} {original}",
                dim.paint(original_label, color),
                " ".repeat(width - original_label.len())
            ),
            format!(
                "{}{} {} {arrow} {}",
                dim.paint(EXPANDS_TO_LABEL, color),
                " ".repeat(width - EXPANDS_TO_LABEL.len()),
                step.from,
                step.to_pretty
            ),
            format!(
                "{}{} {expanded}",
                dim.paint(EXPAND_RESULT_LABEL, color),
                " ".repeat(width - EXPAND_RESULT_LABEL.len())
            ),
        ]
        .join("\n");
    }

    let mut lines = Vec::new();

    if orig_multiline {
        lines.push(dim.paint(original_label, color));
        lines.extend(original.lines().map(|line| format!("  {line}")));
        lines.push(String::new());
    } else {
        lines.push(format!("{} {original}", dim.paint(original_label, color)));
    }

    let step_lines = format_expansion_steps(&entry.steps, dim, color);

    lines.push(dim.paint(EXPANDS_TO_LABEL, color));
    lines.extend(step_lines.iter().cloned());

    if step_lines.len() > 1 {
        lines.push(String::new());
    }

    lines.push(dim.paint(EXPAND_RESULT_LABEL, color));
    lines.extend(expanded.lines().map(|line| format!("  {line}")));

    lines.join("\n")
}

fn format_expansion_steps(steps: &[DefineExpansionStep], dim: &Style, color: bool) -> Vec<String> {
    let arrow = dim.paint("->", color);
    let mut lines = Vec::new();

    for step in steps {
        if step.to_pretty == "No expansion needed." {
            lines.push(format!("  {} {arrow} {}", step.from, dim.paint(&step.to_pretty, color)));
        } else if step.to_pretty.contains('\n') {
            lines.push(format!("  {} {arrow}", step.from));
            lines.extend(step.to_pretty.lines().map(|line| format!("    {line}")));
        } else {
            lines.push(format!("  {} {arrow} {}", step.from, step.to_pretty));
        }
    }

    lines
}

pub(super) fn build_group_node(rule: &GroupRule, ctx: &RenderCtx<'_>) -> TreeNode {
    let name = ctx.suite.interner.resolve(rule.id);
    let counts = if rule.counts.is_empty() {
        String::new()
    } else {
        let list: Vec<&str> = rule.counts.iter().map(|entry| entry.key.as_str()).collect();

        format!(" [also counts: {}]", list.join(", "))
    };

    let detail = format!(
        "groups {}.{} by ({}) and checks counts{counts}",
        rule.target_source,
        rule.target_fact,
        rule.by.join(", ")
    );
    let label = format_rule_label(rule.severity, name, &detail, &format_tags(&rule.tags), ctx.color);

    let node = attach_why(TreeNode::new(label), rule.why.as_ref(), ctx.color);
    let expansions = ctx
        .suite
        .expansions
        .iter()
        .filter(|entry| entry.kind == "group" && entry.owner == name);

    attach_expansions(node, expansions, None, ctx.color)
}

pub(super) fn build_query_node(rule: &QueryRule, ctx: &RenderCtx<'_>) -> TreeNode {
    let name = ctx.suite.interner.resolve(rule.id);
    let filter = if rule.filter.is_some() {
        " when condition holds"
    } else {
        ""
    };
    let detail = format!("checks each {}.{} fact{filter}", rule.source, rule.fact);
    let label = format_rule_label(rule.severity, name, &detail, &format_tags(&rule.tags), ctx.color);

    let node = attach_why(TreeNode::new(label), rule.why.as_ref(), ctx.color);
    let expansions = ctx
        .suite
        .expansions
        .iter()
        .filter(|entry| entry.kind == "query" && entry.owner == name);

    attach_expansions(node, expansions, None, ctx.color)
}

pub(super) fn build_require_any_node(rule: &RequireAnyRule, ctx: &RenderCtx<'_>) -> TreeNode {
    let name = ctx.suite.interner.resolve(rule.id);
    let detail = format!("requires at least one {}.{} fact", rule.source, rule.fact);
    let label = format_rule_label(rule.severity, name, &detail, &format_tags(&rule.tags), ctx.color);

    attach_why(TreeNode::new(label), rule.why.as_ref(), ctx.color)
}

pub(super) fn build_forbid_node(source_name: &str, rule: &ForbidRule, ctx: &RenderCtx<'_>) -> TreeNode {
    let name = ctx.suite.interner.resolve(rule.id);
    let mut detail = "flags matching code pattern".to_string();

    if rule.filter.is_some() {
        detail.push_str(" when condition holds");
    }

    if let Some(capture) = &rule.report {
        detail.push_str(&format!(", report {capture}"));
    }

    let extras = format!("{}{}", format_tags(&rule.tags), format_excludes(&rule.excludes));
    let label = format_rule_label(rule.severity, name, &detail, &extras, ctx.color);

    let node = attach_why(TreeNode::new(label), rule.why.as_ref(), ctx.color);
    let expansions =
        ctx.suite.expansions.iter().filter(|entry| {
            entry.kind == "forbid" && entry.source.as_deref() == Some(source_name) && entry.owner == name
        });

    attach_expansions(node, expansions, None, ctx.color)
}

pub(super) fn build_fact_rule_node(
    source_name: &str,
    rule: &FactRule,
    ctx: &RenderCtx<'_>,
    deferred: bool,
) -> TreeNode {
    let name = ctx.suite.interner.resolve(rule.id);
    let filter = if rule.filter.is_some() {
        " when condition holds"
    } else {
        ""
    };
    let timing = if deferred { " (after derive/compute)" } else { "" };
    let detail = format!("checks each {} fact{filter}{timing}", rule.fact_name);
    let extras = format!("{}{}", format_tags(&rule.tags), format_excludes(&rule.excludes));
    let label = format_rule_label(rule.severity, name, &detail, &extras, ctx.color);

    let node = attach_why(TreeNode::new(label), rule.why.as_ref(), ctx.color);
    let expansions = ctx.suite.expansions.iter().filter(|entry| {
        entry.kind == "fact_rule" && entry.source.as_deref() == Some(source_name) && entry.owner == name
    });

    attach_expansions(node, expansions, None, ctx.color)
}

pub(super) fn build_unique_node(source_name: &str, rule: &UniqueRule, ctx: &RenderCtx<'_>) -> TreeNode {
    let name = ctx.suite.interner.resolve(rule.id);
    let detail = format!(
        "requires unique {source_name}.{} by ({})",
        rule.fact_name,
        rule.keys.join(", ")
    );
    let extras = format!("{}{}", format_tags(&rule.tags), format_excludes(&rule.excludes));
    let label = format_rule_label(rule.severity, name, &detail, &extras, ctx.color);

    attach_why(TreeNode::new(label), rule.why.as_ref(), ctx.color)
}

pub(super) fn build_join_node(rule: &JoinRule, ctx: &RenderCtx<'_>) -> TreeNode {
    let name = ctx.suite.interner.resolve(rule.id);
    let on = if rule.on.is_empty() {
        String::new()
    } else {
        format!(" on ({})", rule.on.join(", "))
    };
    let left = format!("{}.{}", rule.left_source, rule.left_fact);
    let right = format!("{}.{}", rule.right_source, rule.right_fact);
    let detail = match (rule.kind, rule.relation) {
        (JoinKind::Require, JoinRelation::Matching) => format!("requires every {left} to match a {right}{on}"),
        (JoinKind::Require, relation) => {
            format!("requires every {left} to be {} {right}{on}", relation_label(relation))
        }
        (JoinKind::Forbid, relation) => format!("forbids {left} {} {right}{on}", relation_label(relation)),
    };
    let label = format_rule_label(rule.severity, name, &detail, &format_tags(&rule.tags), ctx.color);

    let mut node = TreeNode::new(label);
    let dim = Style::new().fg(Color::BrightBlack);

    for exemption in &rule.exemptions {
        node = node.child(TreeNode::new(dim.paint(&format_exemption(exemption), ctx.color)));
    }

    let node = attach_why(node, rule.why.as_ref(), ctx.color);
    let expansions = ctx
        .suite
        .expansions
        .iter()
        .filter(|entry| entry.kind == "join" && entry.owner == name);

    attach_expansions(node, expansions, Some("unless"), ctx.color)
}

fn format_rule_label(severity: Severity, name: &str, detail: &str, extras: &str, color: bool) -> String {
    let badge = severity_badge(severity, color);

    if color {
        let dim = Style::new().fg(Color::BrightBlack);
        let id = Style::new().bold().paint(name, true);
        let body = dim.paint(&format!("{detail}{extras}"), true);

        format!("{badge} {id}  {body}")
    } else {
        format!("{badge}  {name}  {detail}{extras}")
    }
}

fn attach_why(node: TreeNode, why: Option<&MessageTemplate>, color: bool) -> TreeNode {
    let Some(template) = why else {
        return node;
    };

    let dim = Style::new().fg(Color::BrightBlack);

    node.child(TreeNode::new(
        dim.paint(&format!("why: {}", template.display_text()), color),
    ))
}

pub(super) fn format_ignored(plan: &SourcePlan) -> Option<String> {
    let mut parts = Vec::new();

    if !plan.comments.is_empty() {
        parts.push(format!("comments ({})", format_comment_markers(&plan.comments)));
    }

    if !plan.strings.is_empty() {
        parts.push(format!("strings ({})", format_string_markers(&plan.strings)));
    }

    if !plan.interpolations.is_empty() {
        parts.push(plural(plan.interpolations.len(), "interpolation", "interpolations"));
    }

    if parts.is_empty() { None } else { Some(parts.join(", ")) }
}

fn format_comment_markers(comments: &[CommentSpec]) -> String {
    comments
        .iter()
        .map(|spec| match spec {
            CommentSpec::Line { prefix } => prefix.clone(),
            CommentSpec::Block { start, end } => format!("{start}...{end}"),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn format_string_markers(strings: &[rspot_core::StringSpec]) -> String {
    strings
        .iter()
        .map(|spec| {
            if spec.start == spec.end {
                spec.start.clone()
            } else {
                format!("{}...{}", spec.start, spec.end)
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn format_fact(fact: &FactDef) -> String {
    let base = if fact.per_file {
        format!("{} (per file)", fact.name)
    } else if fact.fields.is_empty() {
        fact.name.clone()
    } else {
        format!("{}({})", fact.name, fact.fields.join(", "))
    };

    let mut extras = Vec::new();

    if !fact.computed.is_empty() {
        let names: Vec<&str> = fact.computed.iter().map(|field| field.name.as_str()).collect();

        extras.push(format!("computed: {}", names.join(", ")));
    }

    if !fact.deferred_computed.is_empty() {
        let names: Vec<&str> = fact.deferred_computed.iter().map(|field| field.name.as_str()).collect();

        extras.push(format!("cross-fact: {}", names.join(", ")));
    }

    if extras.is_empty() {
        base
    } else {
        format!("{base} [{}]", extras.join("; "))
    }
}

pub(super) fn format_cross_step(step: &CrossEvalStep, plans: &[SourcePlan], derives: &[DerivedRule]) -> String {
    match step {
        CrossEvalStep::FactField {
            source,
            fact,
            source_index,
            fact_index,
            field_index,
        } => {
            let field = &plans[*source_index].facts[*fact_index].deferred_computed[*field_index].name;

            format!("computed {source}.{fact}.{field}")
        }
        CrossEvalStep::Derive(idx) => format_derive_step(&derives[*idx]),
    }
}

fn format_derive_step(rule: &DerivedRule) -> String {
    let on = format_on_clause(&rule.on);
    let base = match rule.kind {
        DerivedJoinKind::Transitive => format_transitive_derive(rule, &on),
        DerivedJoinKind::Union => format_union_derive(rule),
        DerivedJoinKind::Inner | DerivedJoinKind::Left => format_join_derive(rule, &on),
    };

    if rule.filter.is_some() {
        format!("{base} (where)")
    } else {
        base
    }
}

fn format_on_clause(on: &[rspot_core::DerivedKeyPair]) -> String {
    if on.is_empty() {
        return String::new();
    }

    let pairs: Vec<String> = on
        .iter()
        .map(|pair| format!("{} == {}", pair.left, pair.right))
        .collect();

    format!(" on ({})", pairs.join(", "))
}

fn format_transitive_derive(rule: &DerivedRule, on: &str) -> String {
    let depth = rule
        .max_depth
        .map_or_else(String::new, |limit| format!(" max depth {limit}"));

    format!(
        "derive {}.{} from {}.{} transitive{on} as {}{depth}",
        rule.output_source, rule.output_fact, rule.left_source, rule.left_fact, rule.alias
    )
}

fn format_union_derive(rule: &DerivedRule) -> String {
    let others: Vec<String> = rule
        .unions
        .iter()
        .map(|(src, fact)| format!("union {src}.{fact}"))
        .collect();

    format!(
        "derive {}.{} from {}.{} {}",
        rule.output_source,
        rule.output_fact,
        rule.left_source,
        rule.left_fact,
        others.join(" ")
    )
}

fn format_join_derive(rule: &DerivedRule, on: &str) -> String {
    let join = if rule.kind == DerivedJoinKind::Left {
        "left join"
    } else {
        "join"
    };

    format!(
        "derive {}.{} from {}.{} {join} {}.{}{on} as {}",
        rule.output_source,
        rule.output_fact,
        rule.left_source,
        rule.left_fact,
        rule.right_source,
        rule.right_fact,
        rule.alias
    )
}

pub(super) fn cross_step_reason(step: &CrossEvalStep, derives: &[DerivedRule]) -> String {
    match step {
        CrossEvalStep::FactField { .. } => {
            "Computes a field that references other facts, before rules depending on it run.".to_string()
        }
        CrossEvalStep::Derive(idx) => derive_step_reason(&derives[*idx]),
    }
}

fn derive_step_reason(rule: &DerivedRule) -> String {
    match rule.kind {
        DerivedJoinKind::Transitive => match rule.max_depth {
            Some(limit) => format!("Follows linked facts up to {limit} hop(s) so rules can query reachability."),
            None => "Follows linked facts transitively (cycle-safe) so rules can query reachability.".to_string(),
        },
        DerivedJoinKind::Union => {
            "Combines facts with matching fields from all input sources without deduplication.".to_string()
        }
        DerivedJoinKind::Left => "Keeps every left fact and attaches matching right facts when present.".to_string(),
        DerivedJoinKind::Inner => "Joins matching facts into a derived fact before downstream rules run.".to_string(),
    }
}

fn format_exemption(exemption: &JoinExemption) -> String {
    let JoinExemption::Related {
        relation,
        source,
        fact,
        on,
    } = exemption
    else {
        return "unless condition holds".to_string();
    };

    let key = if on.is_empty() {
        String::new()
    } else {
        format!(" on ({})", on.join(", "))
    };

    format!("unless {} {source}.{fact}{key}", relation_label(*relation))
}

fn format_tags(tags: &[String]) -> String {
    if tags.is_empty() {
        String::new()
    } else {
        format!(" [tags: {}]", tags.join(", "))
    }
}

fn format_excludes(excludes: &[String]) -> String {
    if excludes.is_empty() {
        String::new()
    } else {
        format!(" (excluding: {})", excludes.join(", "))
    }
}

pub(super) fn format_rule_totals(total: usize, errors: usize, warnings: usize, infos: usize) -> String {
    if total == 0 {
        return "0 rules".to_string();
    }

    let mut breakdown = Vec::new();

    if errors > 0 {
        breakdown.push(plural(errors, "error", "errors"));
    }

    if warnings > 0 {
        breakdown.push(plural(warnings, "warning", "warnings"));
    }

    if infos > 0 {
        breakdown.push(plural(infos, "info", "info"));
    }

    format!("{} ({})", plural(total, "rule", "rules"), breakdown.join(", "))
}

pub(super) fn plural(count: usize, singular: &str, plural: &str) -> String {
    if count == 1 {
        format!("{count} {singular}")
    } else {
        format!("{count} {plural}")
    }
}

fn severity_badge(severity: Severity, color: bool) -> String {
    if color {
        return severity_style(severity).paint(severity_symbol(severity), true);
    }

    match severity {
        Severity::Error => "error".to_string(),
        Severity::Warn => "warn ".to_string(),
        Severity::Info => "info ".to_string(),
    }
}

fn relation_label(relation: JoinRelation) -> &'static str {
    match relation {
        JoinRelation::Matching => "matching",
        JoinRelation::Within => "within",
        JoinRelation::Before => "before",
        JoinRelation::After => "after",
        JoinRelation::SameLine => "on the same line as",
        JoinRelation::Adjacent => "adjacent to",
    }
}
