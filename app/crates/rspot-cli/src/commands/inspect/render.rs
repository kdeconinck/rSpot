// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Tree rendering for extracted facts and unique, group, and join inspection traces.
use std::collections::{BTreeMap, HashSet};

use rspot_ansi::{Color, Style};
use rspot_cmd::CommandIo;
use rspot_core::{
    FactDef, FactInstance, GroupTrace, Interner, JoinExemption, JoinKind, JoinRelation, JoinRule, JoinTrace,
    SourceFile, SourceTable, UniqueBucket, Value,
};
use rspot_output::TreeNode;

use super::matches_fact_filter;
use crate::definition::CompiledSuite;
use crate::format::escape_preview;

pub(super) fn render_directory_facts(
    suite: &CompiledSuite,
    sources: &SourceTable,
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
    fact_filter: Option<&str>,
    color: bool,
    io: &mut CommandIo<'_>,
) -> usize {
    let mut total_facts = 0usize;
    for (source_name, facts) in facts_by_source {
        let defs = suite
            .plans
            .iter()
            .find(|plan| suite.interner.resolve(plan.name) == source_name)
            .map(|plan| plan.facts.as_slice())
            .unwrap_or(&[]);
        let filtered: Vec<&FactInstance> = facts
            .iter()
            .filter(|fact| matches_fact_filter(source_name, &fact.fact_name, fact_filter))
            .collect();
        if filtered.is_empty() {
            continue;
        }

        let _ = writeln!(io.stdout, "Source {source_name}:");
        render_facts(sources, &filtered, defs, color, io);
        total_facts += filtered.len();
    }

    total_facts
}

pub(super) fn render_facts(
    sources: &SourceTable,
    facts: &[&FactInstance],
    defs: &[FactDef],
    color: bool,
    io: &mut CommandIo<'_>,
) {
    for fact in facts {
        let tree = build_fact_tree(sources.get(fact.source_id), fact, defs, color);
        let _ = writeln!(io.stdout, "{}\n", tree.render());
    }
}

fn build_fact_tree(file: &SourceFile, fact: &FactInstance, defs: &[FactDef], color: bool) -> TreeNode {
    let (local_computed, deferred_computed) = collect_computed_sets(defs, &fact.fact_name);
    let pos = file.position(fact.span.start);
    let label = format!(
        "{} {}@{}:{} [{}..{}]",
        Style::new().bold().paint(&fact.fact_name, color),
        fact.file_path,
        pos.line,
        pos.column,
        fact.span.start,
        fact.span.end
    );
    let mut root = TreeNode::new(label);
    for (name, value) in &fact.fields {
        let child = format_fact_field(name, value, &local_computed, &deferred_computed, color);
        root = root.child(TreeNode::new(child));
    }
    root
}

fn collect_computed_sets<'a>(defs: &'a [FactDef], fact_name: &str) -> (HashSet<&'a str>, HashSet<&'a str>) {
    defs.iter()
        .find(|def| def.name == fact_name)
        .map(|def| {
            let local = def.computed.iter().map(|field| field.name.as_str()).collect();
            let deferred = def.deferred_computed.iter().map(|field| field.name.as_str()).collect();
            (local, deferred)
        })
        .unwrap_or_default()
}

fn format_fact_field(
    name: &str,
    value: &Value,
    local_computed: &HashSet<&str>,
    deferred_computed: &HashSet<&str>,
    color: bool,
) -> String {
    let key_style = Style::new().fg(Color::Cyan);
    let dim_style = Style::new().fg(Color::BrightBlack);
    let tag = if deferred_computed.contains(name) {
        format!(" {}", dim_style.paint("(cross-fact)", color))
    } else if local_computed.contains(name) {
        format!(" {}", dim_style.paint("(computed)", color))
    } else {
        String::new()
    };
    format!("{}: {}{tag}", key_style.paint(name, color), format_value(value))
}

pub(super) fn render_unique_buckets(
    buckets: &[UniqueBucket],
    interner: &Interner,
    color: bool,
    io: &mut CommandIo<'_>,
) {
    if buckets.is_empty() {
        return;
    }

    let header = Style::new().bold();
    let warn = Style::new().fg(Color::Yellow);
    let mut root = TreeNode::new(header.paint("Unique buckets", color));

    for bucket in buckets {
        let rule_name = interner.resolve(bucket.rule_id);
        let key_text = bucket
            .key_fields
            .iter()
            .zip(&bucket.key)
            .map(|(field, val)| format!("{field}={val}"))
            .collect::<Vec<_>>()
            .join(", ");
        let label = format!(
            "{rule_name} ({}) [{key_text}]",
            if bucket.duplicates.is_empty() {
                "unique".to_string()
            } else {
                warn.paint(&format!("{} duplicate(s)", bucket.duplicates.len()), color)
            }
        );
        let mut node = TreeNode::new(label);
        node = node.child(TreeNode::new(format!(
            "kept: {}@{}:{}",
            bucket.kept.file_path, bucket.kept.line, bucket.kept.span.start
        )));
        for dup in &bucket.duplicates {
            node = node.child(TreeNode::new(format!(
                "duplicate: {}@{}:{}",
                dup.file_path, dup.line, dup.span.start
            )));
        }
        root = root.child(node);
    }

    let _ = writeln!(io.stdout, "{}\n", root.render());
}

pub(super) fn render_group_traces(traces: &[GroupTrace], interner: &Interner, color: bool, io: &mut CommandIo<'_>) {
    if traces.is_empty() {
        return;
    }

    let header = Style::new().bold();
    let warn = Style::new().fg(Color::Yellow);
    let mut root = TreeNode::new(header.paint("Group traces", color));

    for group in traces {
        let rule_name = interner.resolve(group.rule_id);
        let key_text = group
            .by
            .iter()
            .zip(&group.key)
            .map(|(field, val)| format!("{field}={val}"))
            .collect::<Vec<_>>()
            .join(", ");
        let status = if group.violated {
            warn.paint("violated", color)
        } else {
            "ok".to_string()
        };
        let mut node = TreeNode::new(format!("{rule_name} [{key_text}] count={} ({status})", group.count));
        for (name, val) in &group.secondary_counts {
            node = node.child(TreeNode::new(format!("count({name}) = {val}")));
        }
        node = node.child(TreeNode::new(format!(
            "representative: {}@line {}",
            group.representative.file_path, group.representative.line
        )));
        root = root.child(node);
    }

    let _ = writeln!(io.stdout, "{}\n", root.render());
}

pub(super) fn render_join_traces(
    traces: &[JoinTrace],
    rules: &[JoinRule],
    interner: &Interner,
    color: bool,
    io: &mut CommandIo<'_>,
) {
    if traces.is_empty() {
        return;
    }

    let mut root = TreeNode::new(Style::new().bold().paint("Join traces", color));
    for (trace, rule) in traces.iter().zip(rules) {
        root = root.child(build_join_trace_node(trace, rule, interner, color));
    }

    let _ = writeln!(io.stdout, "{}\n", root.render());
}

fn build_join_trace_node(trace: &JoinTrace, rule: &JoinRule, interner: &Interner, color: bool) -> TreeNode {
    let rule_name = interner.resolve(trace.rule_id);
    let kind = match trace.kind {
        JoinKind::Require => "require",
        JoinKind::Forbid => "forbid",
    };
    let rel = relation_label(trace.relation);
    let mut node = TreeNode::new(format!(
        "{kind} {rule_name}: {}.{} {rel} {}.{}",
        trace.left_source, trace.left_fact, trace.right_source, trace.right_fact
    ));
    for entry in &trace.entries {
        node = node.child(TreeNode::new(format_join_entry(entry, rule, color)));
    }
    node
}

fn format_join_entry(entry: &rspot_core::JoinTraceEntry, rule: &JoinRule, color: bool) -> String {
    let dim = Style::new().fg(Color::BrightBlack);
    let warn = Style::new().fg(Color::Yellow);
    let outcome = if entry.exempted_by.is_some() {
        dim.paint("exempted", color)
    } else if entry.violated {
        warn.paint("violated", color)
    } else {
        "ok".to_string()
    };
    let mut text = format!(
        "{}@line {} matched={} ({outcome})",
        entry.left.file_path, entry.left.line, entry.matched
    );
    if let Some(parent) = &entry.parent {
        text.push_str(&format!(" parent={}@line {}", parent.fact_name, parent.line));
    }
    if let Some(idx) = entry.exempted_by {
        let reason = format_exemption(&rule.exemptions[idx]);
        text.push_str(&format!(" [{reason}]"));
    }
    text
}

fn format_exemption(exemption: &JoinExemption) -> String {
    match exemption {
        JoinExemption::Condition(_) => "unless condition".to_string(),
        JoinExemption::Related {
            relation, source, fact, ..
        } => format!("unless {} {source}.{fact}", relation_label(*relation)),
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

fn format_value(value: &Value) -> String {
    match value {
        Value::Str(text) => format!("\"{}\"", escape_preview(text)),
        Value::IntText(text) => text.clone(),
        Value::Int(num) => num.to_string(),
        Value::Bool(flag) => flag.to_string(),
    }
}
