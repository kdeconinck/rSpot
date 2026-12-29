// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Handler for the `rspot inspect <def> <file|dir>` subcommand.
mod render;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use rspot_cmd::{ArgSpec, Command, CommandIo, CommandSpec, FlagSpec, ParsedArgs};
use rspot_core::{
    EvalError, FactInstance, Interner, SourceTable, evaluate_cross_plan, extract_facts, trace_groups, trace_joins,
    trace_unique,
};

use crate::commands::analyze::load_sources;
use crate::definition::{CompiledSuite, load_definition};
use render::{render_directory_facts, render_facts, render_group_traces, render_join_traces, render_unique_buckets};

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
        let ctx = FileInspectCtx {
            suite,
            sources: &sources,
            file,
            fact_filter,
            show_header,
            index,
            color,
        };

        if !inspect_file_with_plan(plan, &ctx, io) {
            return ExitCode::FAILURE;
        }
    }

    ExitCode::SUCCESS
}

struct FileInspectCtx<'a> {
    suite: &'a CompiledSuite,
    sources: &'a SourceTable,
    file: &'a rspot_core::SourceFile,
    fact_filter: Option<&'a str>,
    show_header: bool,
    index: usize,
    color: bool,
}

fn inspect_file_with_plan(plan: &rspot_core::SourcePlan, ctx: &FileInspectCtx<'_>, io: &mut CommandIo<'_>) -> bool {
    let facts = match extract_facts(plan, ctx.file) {
        Ok(facts) => facts,
        Err(errors) => {
            write_eval_errors(io, ctx.sources, &ctx.suite.interner, errors);

            return false;
        }
    };

    let source_name = ctx.suite.interner.resolve(plan.name);
    let filtered: Vec<&FactInstance> = facts
        .iter()
        .filter(|fact| matches_fact_filter(source_name, &fact.fact_name, ctx.fact_filter))
        .collect();

    if ctx.show_header {
        if ctx.index > 0 {
            let _ = writeln!(io.stdout);
        }

        let _ = writeln!(io.stdout, "Source {source_name}:");
    }

    render_facts(ctx.sources, &filtered, &plan.facts, ctx.color, io);
    let _ = writeln!(io.stdout, "Inspected {}: {} fact(s).", ctx.file.path(), filtered.len());

    true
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
        let plan_facts = extract_plan_facts(plan, sources, &mut errors);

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

fn extract_plan_facts(
    plan: &rspot_core::SourcePlan,
    sources: &SourceTable,
    errors: &mut Vec<EvalError>,
) -> Vec<FactInstance> {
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

    plan_facts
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
    let unique_buckets = trace_unique_rules(suite, facts_by_source, &mut errors);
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

fn trace_unique_rules(
    suite: &CompiledSuite,
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
    errors: &mut Vec<EvalError>,
) -> Vec<rspot_core::UniqueBucket> {
    let mut unique_buckets = Vec::new();

    for plan in &suite.plans {
        let source_name = suite.interner.resolve(plan.name);
        let Some(facts) = facts_by_source.get(source_name) else {
            continue;
        };

        match trace_unique(plan, facts) {
            Ok(found) => unique_buckets.extend(found),
            Err(found) => errors.extend(found),
        }
    }

    unique_buckets
}

pub(super) fn matches_fact_filter(source: &str, fact: &str, filter: Option<&str>) -> bool {
    let Some(filter) = filter else {
        return true;
    };

    if let Some((want_source, want_fact)) = filter.split_once('.') {
        return source == want_source && fact == want_fact;
    }

    fact == filter || source == filter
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
