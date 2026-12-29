// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Handler for the `rspot inspect <def> <file|dir>` subcommand.
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use rspot_ansi::{Color, Style};
use rspot_cmd::{ArgSpec, Command, CommandIo, CommandSpec, FlagSpec, ParsedArgs};
use rspot_core::{
    EvalError, FactDef, FactInstance, GroupTrace, Interner, JoinExemption, JoinKind, JoinRelation, JoinRule, JoinTrace,
    SourceFile, SourceTable, UniqueBucket, Value, evaluate_cross_plan, extract_facts, trace_groups, trace_joins,
    trace_unique,
};
use rspot_output::TreeNode;

use crate::commands::analyze::load_sources;
use crate::definition::{CompiledSuite, load_definition};
use crate::format::escape_preview;

/// Dumps extracted facts, cross-fact computed fields, derived facts, and cross-file rule traces.
pub struct InspectCommand;

impl Command for InspectCommand {
    fn spec(&self) -> CommandSpec {
        CommandSpec::new(
            "inspect",
            "Dump extracted facts, derived facts, and cross-file traces for a file or directory.",
        )
        .arg(ArgSpec::required("def", "Path to the .rspot definition file."))
        .arg(ArgSpec::required("target", "Target file or directory to inspect."))
        .flag(FlagSpec::option(
            "fact",
            "Filter displayed facts and derived facts to one name (e.g. 'Route' or 'Flow.Cycles').",
        ))
        .flag(FlagSpec::flag("no-color", "Disable ANSI color output.").short('n'))
    }

    fn run(&self, args: &ParsedArgs, io: &mut CommandIo<'_>) -> ExitCode {
        let color = io.color && !args.has_flag("no-color");
        io.color = color;
        let def_path = Path::new(&args.positionals()[0]);
        let target_path = Path::new(&args.positionals()[1]);
        let fact_filter = args.option("fact");

        let loaded = match load_definition(def_path) {
            Ok(loaded) => loaded,
            Err(message) => {
                io.write_error(&message);

                return ExitCode::FAILURE;
            }
        };

        let suite = loaded.suite;

        if target_path.is_dir() {
            return inspect_directory(&suite, target_path, fact_filter, color, io);
        }

        inspect_single_file(&suite, target_path, fact_filter, color, io)
    }
}

fn inspect_single_file(
    suite: &CompiledSuite,
    target_path: &Path,
    fact_filter: Option<&str>,
    color: bool,
    io: &mut CommandIo<'_>,
) -> ExitCode {
    let content = match fs::read_to_string(target_path) {
        Ok(text) => text,
        Err(err) => {
            io.write_error(&format!("Cannot read '{}': {err}.", target_path.display()));

            return ExitCode::FAILURE;
        }
    };

    let display_path = target_path.to_string_lossy().replace('\\', "/");
    let mut sources = SourceTable::new();
    let source_id = sources.add(display_path.clone(), content);
    let file = sources.get(source_id);
    let plans = suite.matching_plans(&display_path);

    if plans.is_empty() {
        io.write_error(&format!("No source block matches '{display_path}'."));

        return ExitCode::FAILURE;
    }

    let show_header = plans.len() > 1;

    for (index, plan) in plans.into_iter().enumerate() {
        let facts = match extract_facts(plan, file) {
            Ok(facts) => facts,
            Err(errors) => {
                write_eval_errors(io, &sources, &suite.interner, errors);
                return ExitCode::FAILURE;
            }
        };
        let source_name = suite.interner.resolve(plan.name);
        let filtered: Vec<&FactInstance> = facts
            .iter()
            .filter(|fact| matches_fact_filter(source_name, &fact.fact_name, fact_filter))
            .collect();

        if show_header {
            if index > 0 {
                let _ = writeln!(io.stdout);
            }

            let _ = writeln!(io.stdout, "Source {source_name}:");
        }

        render_facts(&sources, &filtered, &plan.facts, color, io);
        let _ = writeln!(io.stdout, "Inspected {}: {} fact(s).", file.path(), filtered.len());
    }

    ExitCode::SUCCESS
}

fn inspect_directory(
    suite: &CompiledSuite,
    root: &Path,
    fact_filter: Option<&str>,
    color: bool,
    io: &mut CommandIo<'_>,
) -> ExitCode {
    let sources = match load_sources(suite, root) {
        Ok(table) => table,
        Err(message) => {
            io.write_error(&message);
            return ExitCode::FAILURE;
        }
    };

    let facts_by_source = match extract_directory_facts(suite, &sources) {
        Ok(facts) => facts,
        Err(errors) => {
            write_eval_errors(io, &sources, &suite.interner, errors);
            return ExitCode::FAILURE;
        }
    };

    let total_facts = render_directory_facts(suite, &sources, &facts_by_source, fact_filter, color, io);
    let (unique_buckets, group_traces, join_traces) = match trace_directory_rules(suite, &facts_by_source) {
        Ok(traces) => traces,
        Err(errors) => {
            write_eval_errors(io, &sources, &suite.interner, errors);
            return ExitCode::FAILURE;
        }
    };

    if fact_filter.is_none() {
        render_unique_buckets(&unique_buckets, &suite.interner, color, io);
        render_group_traces(&group_traces, &suite.interner, color, io);
        render_join_traces(&join_traces, &suite.joins, &suite.interner, color, io);
    }

    let _ = writeln!(
        io.stdout,
        "Inspected {}: {total_facts} fact(s), {} unique bucket(s), {} group(s), {} join trace(s).",
        root.display(),
        unique_buckets.len(),
        group_traces.len(),
        join_traces.len()
    );

    ExitCode::SUCCESS
}

fn extract_directory_facts(
    suite: &CompiledSuite,
    sources: &SourceTable,
) -> Result<BTreeMap<String, Vec<FactInstance>>, Vec<EvalError>> {
    let mut facts_by_source = BTreeMap::new();
    let mut errors = Vec::new();

    for plan in &suite.plans {
        let source_name = suite.interner.resolve(plan.name).to_string();
        let mut plan_facts = Vec::new();
        for file in sources.iter().filter(|file| plan.matches_path(file.path())) {
            match extract_facts(plan, file) {
                Ok(found) => plan_facts.extend(found),
                Err(found) => errors.extend(found),
            }
        }
        plan_facts.sort_by(|a, b| {
            a.file_path
                .cmp(&b.file_path)
                .then_with(|| a.span.start.cmp(&b.span.start))
        });
        facts_by_source.insert(source_name, plan_facts);
    }

    if !suite.cross_plan.is_empty()
        && let Err(found) = evaluate_cross_plan(&suite.cross_plan, &suite.plans, &suite.derives, &mut facts_by_source)
    {
        errors.extend(found);
    }

    if errors.is_empty() {
        Ok(facts_by_source)
    } else {
        Err(errors)
    }
}

fn render_directory_facts(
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

type DirectoryTraces = (
    Vec<rspot_core::UniqueBucket>,
    Vec<rspot_core::GroupTrace>,
    Vec<rspot_core::JoinTrace>,
);

fn trace_directory_rules(
    suite: &CompiledSuite,
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
) -> Result<DirectoryTraces, Vec<EvalError>> {
    let mut errors = Vec::new();
    let mut unique_buckets = Vec::new();
    for plan in &suite.plans {
        let source_name = suite.interner.resolve(plan.name);
        if let Some(facts) = facts_by_source.get(source_name) {
            match trace_unique(plan, facts) {
                Ok(found) => unique_buckets.extend(found),
                Err(found) => errors.extend(found),
            }
        }
    }

    let group_traces = trace_groups(&suite.groups, facts_by_source).unwrap_or_else(|found| {
        errors.extend(found);
        Vec::new()
    });
    let join_traces = trace_joins(&suite.joins, facts_by_source).unwrap_or_else(|found| {
        errors.extend(found);
        Vec::new()
    });

    if errors.is_empty() {
        Ok((unique_buckets, group_traces, join_traces))
    } else {
        Err(errors)
    }
}

fn matches_fact_filter(source: &str, fact: &str, filter: Option<&str>) -> bool {
    let Some(filter) = filter else {
        return true;
    };
    if let Some((want_source, want_fact)) = filter.split_once('.') {
        return source == want_source && fact == want_fact;
    }
    fact == filter || source == filter
}

fn render_facts(sources: &SourceTable, facts: &[&FactInstance], defs: &[FactDef], color: bool, io: &mut CommandIo<'_>) {
    for fact in facts {
        let tree = build_fact_tree(sources.get(fact.source_id), fact, defs, color);
        let _ = writeln!(io.stdout, "{}\n", tree.render());
    }
}

fn build_fact_tree(file: &SourceFile, fact: &FactInstance, defs: &[FactDef], color: bool) -> TreeNode {
    let header_style = Style::new().bold();
    let key_style = Style::new().fg(Color::Cyan);
    let dim_style = Style::new().fg(Color::BrightBlack);
    let (local_computed, deferred_computed): (HashSet<&str>, HashSet<&str>) = defs
        .iter()
        .find(|def| def.name == fact.fact_name)
        .map(|def| {
            let local = def.computed.iter().map(|field| field.name.as_str()).collect();
            let deferred = def.deferred_computed.iter().map(|field| field.name.as_str()).collect();
            (local, deferred)
        })
        .unwrap_or_default();
    let pos = file.position(fact.span.start);
    let label = format!(
        "{} {}@{}:{} [{}..{}]",
        header_style.paint(&fact.fact_name, color),
        fact.file_path,
        pos.line,
        pos.column,
        fact.span.start,
        fact.span.end
    );
    let mut root = TreeNode::new(label);

    for (name, value) in &fact.fields {
        let tag = if deferred_computed.contains(name.as_str()) {
            format!(" {}", dim_style.paint("(cross-fact)", color))
        } else if local_computed.contains(name.as_str()) {
            format!(" {}", dim_style.paint("(computed)", color))
        } else {
            String::new()
        };
        let child = format!("{}: {}{tag}", key_style.paint(name, color), format_value(value));
        root = root.child(TreeNode::new(child));
    }

    root
}

fn render_unique_buckets(buckets: &[UniqueBucket], interner: &Interner, color: bool, io: &mut CommandIo<'_>) {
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

fn render_group_traces(traces: &[GroupTrace], interner: &Interner, color: bool, io: &mut CommandIo<'_>) {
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

fn render_join_traces(
    traces: &[JoinTrace],
    rules: &[JoinRule],
    interner: &Interner,
    color: bool,
    io: &mut CommandIo<'_>,
) {
    if traces.is_empty() {
        return;
    }

    let header = Style::new().bold();
    let dim = Style::new().fg(Color::BrightBlack);
    let warn = Style::new().fg(Color::Yellow);
    let mut root = TreeNode::new(header.paint("Join traces", color));

    for (trace, rule) in traces.iter().zip(rules) {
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
            node = node.child(TreeNode::new(text));
        }

        root = root.child(node);
    }

    let _ = writeln!(io.stdout, "{}\n", root.render());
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

fn write_eval_errors(io: &mut CommandIo<'_>, sources: &SourceTable, interner: &Interner, errors: Vec<EvalError>) {
    for err in errors {
        let location = sources
            .iter()
            .find(|file| file.path() == err.file_path)
            .map(|file| {
                let pos = file.position(err.span.start);
                format!("{}@{}:{}", err.file_path, pos.line, pos.column)
            })
            .unwrap_or_else(|| err.file_path.clone());
        let subject = err.display_subject(interner);
        io.write_error(&format!("{location}: {subject}: {}", err.message));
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
