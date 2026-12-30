// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Handler for the `rspot plan <def>` subcommand.
mod format;

use std::path::Path;
use std::process::ExitCode;

use rspot_ansi::{Color, Style};
use rspot_cmd::{ArgSpec, Command, CommandIo, CommandSpec, FlagSpec, ParsedArgs};
use rspot_core::{CrossEvalStep, Severity, format_define, format_file_set, format_pattern_decl};
use rspot_output::TreeNode;

use crate::definition::{CompiledSuite, ImportRecord, load_definition};
use format::{
    attach_expansions, build_fact_rule_node, build_forbid_node, build_group_node, build_join_node, build_query_node,
    build_require_any_node, build_unique_node, cross_step_reason, format_cross_step, format_fact, format_ignored,
    format_rule_totals, plural,
};

/// Displays the execution plan as ordered phases explaining what runs, how, and why.
pub struct PlanCommand;

impl Command for PlanCommand {
    fn spec(&self) -> CommandSpec {
        CommandSpec::new(
            "plan",
            "Explain the execution plan, dependencies, and rules of a definition.",
        )
        .arg(ArgSpec::required("def", "Path to the .rspot definition file."))
        .flag(FlagSpec::flag("verbose", "Include lowered internal IR counts (tokens, patterns).").short('v'))
        .flag(FlagSpec::flag("no-color", "Disable ANSI color output.").short('n'))
    }

    fn run(&self, args: &ParsedArgs, io: &mut CommandIo<'_>) -> ExitCode {
        let color = io.color && !args.has_flag("no-color");
        let verbose = args.has_flag("verbose");

        io.color = color;
        let def_path = Path::new(&args.positionals()[0]);
        let loaded = match load_definition(def_path) {
            Ok(loaded) => loaded,
            Err(message) => {
                io.write_error(&message);

                return ExitCode::FAILURE;
            }
        };

        let opts = PlanRenderOptions { color, verbose };

        render_full_plan(&loaded, &def_path.display().to_string(), opts, io);

        ExitCode::SUCCESS
    }
}

#[derive(Clone, Copy)]
struct PlanRenderOptions {
    color: bool,
    verbose: bool,
}

struct PipelinePhases {
    has_cross: bool,
    has_rules: bool,
}

fn render_full_plan(
    loaded: &crate::definition::LoadedDefinition,
    def_name: &str,
    opts: PlanRenderOptions,
    io: &mut CommandIo<'_>,
) {
    let ctx = RenderCtx {
        suite: &loaded.suite,
        color: opts.color,
        verbose: opts.verbose,
    };

    let phases = PipelinePhases {
        has_cross: !loaded.suite.cross_plan.is_empty(),
        has_rules: has_cross_phase_rules(&loaded.suite),
    };

    render_header(def_name, &phases, &ctx, io);

    if loaded.imports.len() > 1 {
        render_imports(&loaded.imports, opts.color, io);
    }

    if !loaded.suite.defines.is_empty() {
        render_definitions(&loaded.suite, opts.color, io);
    }

    if !loaded.suite.file_sets.is_empty() {
        render_file_sets(&loaded.suite, opts.color, io);
    }

    if !loaded.suite.patterns.is_empty() {
        render_patterns(&loaded.suite, opts.color, io);
    }

    render_extract_phase(&ctx, io);
    let mut step = 2;

    if phases.has_cross {
        render_cross_phase(step, &ctx, io);
        step += 1;
    }

    if phases.has_rules {
        render_cross_rules_phase(step, &ctx, io);
    }

    render_summary(&loaded.suite, io);
}

pub(super) struct RenderCtx<'a> {
    pub(super) suite: &'a CompiledSuite,
    pub(super) color: bool,
    verbose: bool,
}

fn render_header(def_name: &str, flags: &PipelinePhases, ctx: &RenderCtx<'_>, io: &mut CommandIo<'_>) {
    let bold = Style::new().bold();
    let dim = Style::new().fg(Color::BrightBlack);
    let mut phases = vec!["1. Scan & extract"];

    if flags.has_cross {
        phases.push("2. Derive & compute");
    }

    if flags.has_rules {
        phases.push(if flags.has_cross {
            "3. Cross-file rules"
        } else {
            "2. Cross-file rules"
        });
    }

    let _ = writeln!(io.stdout, "{}", bold.paint(&format!("Plan for {def_name}"), ctx.color));
    let _ = writeln!(
        io.stdout,
        "{}\n",
        dim.paint(&format!("Pipeline: {}", phases.join("  ->  ")), ctx.color)
    );
}

fn render_imports(imports: &[ImportRecord], color: bool, io: &mut CommandIo<'_>) {
    let header = Style::new().bold();
    let dim = Style::new().fg(Color::BrightBlack);
    let mut root = TreeNode::new(header.paint("Definition files (load order)", color));

    for (idx, record) in imports.iter().enumerate() {
        let mut node = TreeNode::new(format!("{}. {}", idx + 1, record.path));

        for target in &record.imports {
            node = node.child(TreeNode::new(dim.paint(&format!("imports \"{target}\""), color)));
        }

        root = root.child(node);
    }

    let _ = writeln!(io.stdout, "{}\n", root.render());
}

fn render_definitions(suite: &CompiledSuite, color: bool, io: &mut CommandIo<'_>) {
    let header = Style::new().bold();
    let mut root = TreeNode::new(header.paint("Definitions", color));

    for def in &suite.defines {
        root = root.child(TreeNode::new(format_define(def)));
    }

    let _ = writeln!(io.stdout, "{}\n", root.render());
}

fn render_file_sets(suite: &CompiledSuite, color: bool, io: &mut CommandIo<'_>) {
    let header = Style::new().bold();
    let mut root = TreeNode::new(header.paint("File sets", color));

    for file_set in &suite.file_sets {
        root = root.child(TreeNode::new(format_file_set(file_set)));
    }

    let _ = writeln!(io.stdout, "{}\n", root.render());
}

fn render_patterns(suite: &CompiledSuite, color: bool, io: &mut CommandIo<'_>) {
    let header = Style::new().bold();
    let mut root = TreeNode::new(header.paint("Patterns", color));

    for decl in &suite.patterns {
        root = root.child(TreeNode::new(format_pattern_decl(decl)));
    }

    let _ = writeln!(io.stdout, "{}\n", root.render());
}

fn render_extract_phase(ctx: &RenderCtx<'_>, io: &mut CommandIo<'_>) {
    let mut root = TreeNode::new(Style::new().bold().paint("1. Scan & extract", ctx.color));

    for plan in &ctx.suite.plans {
        root = root.child(build_extract_plan_node(plan, ctx));
    }

    let _ = writeln!(io.stdout, "{}\n", root.render());
}

fn build_extract_plan_node(plan: &rspot_core::SourcePlan, ctx: &RenderCtx<'_>) -> TreeNode {
    let cyan = Style::new().fg(Color::Cyan);
    let dim = Style::new().fg(Color::BrightBlack);
    let name = ctx.suite.interner.resolve(plan.name);
    let label = format!("{}  ({})", cyan.paint(name, ctx.color), plan.includes.join(", "));
    let mut node = TreeNode::new(label);

    if let Some(file_set) = &plan.file_set {
        node = node.child(TreeNode::new(format!("from file set: {file_set}")));
    }

    if !plan.excludes.is_empty() {
        node = node.child(TreeNode::new(format!("excluding: {}", plan.excludes.join(", "))));
    }

    if !plan.presets.is_empty() {
        node = node.child(TreeNode::new(format!("presets: {}", plan.presets.join(", "))));
    }

    if let Some(ignored) = format_ignored(plan) {
        node = node.child(TreeNode::new(format!("ignore: {ignored}")));
    }

    if let Some(facts_node) = build_facts_node(name, plan, ctx) {
        node = node.child(facts_node);
    }

    if let Some(rules_node) = build_per_file_rules_node(name, plan, ctx) {
        node = node.child(rules_node);
    }

    if ctx.verbose {
        let details = format!(
            "internal: {} token(s), {} pattern(s)",
            plan.tokens.len(),
            plan.patterns.len()
        );

        node = node.child(TreeNode::new(dim.paint(&details, ctx.color)));
    }

    node
}

fn build_facts_node(name: &str, plan: &rspot_core::SourcePlan, ctx: &RenderCtx<'_>) -> Option<TreeNode> {
    if plan.facts.is_empty() {
        return None;
    }

    let mut facts_node = TreeNode::new("facts".to_string());

    for fact in &plan.facts {
        let fact_expansions =
            ctx.suite.expansions.iter().filter(|entry| {
                entry.kind == "fact" && entry.source.as_deref() == Some(name) && entry.owner == fact.name
            });
        let fact_node = attach_expansions(TreeNode::new(format_fact(fact)), fact_expansions, "expanded", ctx.color);

        facts_node = facts_node.child(fact_node);
    }

    Some(facts_node)
}

fn build_per_file_rules_node(name: &str, plan: &rspot_core::SourcePlan, ctx: &RenderCtx<'_>) -> Option<TreeNode> {
    if plan.rules.is_empty() && plan.fact_rules.iter().all(|rule| rule.deferred) {
        return None;
    }

    let mut rules_node = TreeNode::new("rules (per file)".to_string());

    for rule in &plan.rules {
        rules_node = rules_node.child(build_forbid_node(name, rule, ctx));
    }

    for rule in plan.fact_rules.iter().filter(|rule| !rule.deferred) {
        rules_node = rules_node.child(build_fact_rule_node(name, rule, ctx, false));
    }

    Some(rules_node)
}

fn render_cross_phase(step_num: usize, ctx: &RenderCtx<'_>, io: &mut CommandIo<'_>) {
    let labels: Vec<String> = ctx
        .suite
        .cross_plan
        .steps
        .iter()
        .map(|step| format_cross_step(step, &ctx.suite.plans, &ctx.suite.derives))
        .collect();

    let title = format!("{step_num}. Derive & compute (topological order)");
    let mut root = TreeNode::new(Style::new().bold().paint(&title, ctx.color));

    for (idx, step) in ctx.suite.cross_plan.steps.iter().enumerate() {
        root = root.child(build_cross_step_node(idx, step, &labels, ctx));
    }

    let _ = writeln!(io.stdout, "{}\n", root.render());
}

fn build_cross_step_node(idx: usize, step: &CrossEvalStep, labels: &[String], ctx: &RenderCtx<'_>) -> TreeNode {
    let dim = Style::new().fg(Color::BrightBlack);
    let mut node = TreeNode::new(format!("{}. {}", idx + 1, labels[idx]));

    if let Some(deps) = ctx.suite.cross_plan.dependencies.get(idx) {
        for &dep in deps {
            let text = format!("after {}. {}", dep + 1, labels[dep]);

            node = node.child(TreeNode::new(dim.paint(&text, ctx.color)));
        }
    }

    let reason = cross_step_reason(step, &ctx.suite.derives);

    node = node.child(TreeNode::new(dim.paint(&format!("why: {reason}"), ctx.color)));
    let step_expansions = ctx
        .suite
        .expansions
        .iter()
        .filter(|entry| matches_step_expansion(entry, step, ctx.suite));

    attach_expansions(node, step_expansions, "expanded", ctx.color)
}

fn matches_step_expansion(entry: &rspot_core::DefineExpansion, step: &CrossEvalStep, suite: &CompiledSuite) -> bool {
    match step {
        CrossEvalStep::FactField {
            source,
            fact,
            source_index,
            fact_index,
            field_index,
        } => {
            let field = &suite.plans[*source_index].facts[*fact_index].deferred_computed[*field_index].name;

            entry.kind == "fact"
                && entry.source.as_deref() == Some(source.as_str())
                && entry.owner == *fact
                && entry.field.as_deref() == Some(field.as_str())
        }
        CrossEvalStep::Derive(derive_idx) => {
            let rule = &suite.derives[*derive_idx];
            let owner = format!("{}.{}", rule.output_source, rule.output_fact);

            entry.kind == "derive" && entry.owner == owner
        }
    }
}

fn render_cross_rules_phase(step_num: usize, ctx: &RenderCtx<'_>, io: &mut CommandIo<'_>) {
    let header = Style::new().bold();
    let title = format!("{step_num}. Cross-file & cross-source rules");
    let mut root = TreeNode::new(header.paint(&title, ctx.color));

    for plan in &ctx.suite.plans {
        let source_name = ctx.suite.interner.resolve(plan.name);

        for rule in &plan.unique_rules {
            root = root.child(build_unique_node(source_name, rule, ctx));
        }

        for rule in plan.fact_rules.iter().filter(|rule| rule.deferred) {
            root = root.child(build_fact_rule_node(source_name, rule, ctx, true));
        }
    }

    for rule in &ctx.suite.joins {
        root = root.child(build_join_node(rule, ctx));
    }

    for rule in &ctx.suite.groups {
        root = root.child(build_group_node(rule, ctx));
    }

    for rule in &ctx.suite.queries {
        root = root.child(build_query_node(rule, ctx));
    }

    for rule in &ctx.suite.require_any {
        root = root.child(build_require_any_node(rule, ctx));
    }

    let _ = writeln!(io.stdout, "{}\n", root.render());
}

fn render_summary(suite: &CompiledSuite, io: &mut CommandIo<'_>) {
    let sources = suite.plans.len();
    let facts: usize = suite.plans.iter().map(|plan| plan.facts.len()).sum();
    let (errors, warnings, infos) = count_suite_severities(suite);
    let total_rules = errors + warnings + infos;

    let mut parts = vec![plural(sources, "source", "sources")];

    if facts > 0 {
        parts.push(plural(facts, "fact", "facts"));
    }

    if !suite.cross_plan.is_empty() {
        parts.push(plural(
            suite.cross_plan.steps.len(),
            "derive/compute step",
            "derive/compute steps",
        ));
    }

    if !suite.defines.is_empty() {
        parts.push(plural(suite.defines.len(), "definition", "definitions"));
    }

    if !suite.file_sets.is_empty() {
        parts.push(plural(suite.file_sets.len(), "file set", "file sets"));
    }

    if !suite.patterns.is_empty() {
        parts.push(plural(suite.patterns.len(), "pattern", "patterns"));
    }

    parts.push(format_rule_totals(total_rules, errors, warnings, infos));
    let _ = writeln!(io.stdout, "Summary: {}.", parts.join(", "));
}

fn count_suite_severities(suite: &CompiledSuite) -> (usize, usize, usize) {
    let mut errors = 0usize;
    let mut warnings = 0usize;
    let mut infos = 0usize;
    let mut count = |sev: Severity| match sev {
        Severity::Error => errors += 1,
        Severity::Warn => warnings += 1,
        Severity::Info => infos += 1,
    };

    for plan in &suite.plans {
        plan.rules.iter().for_each(|rule| count(rule.severity));
        plan.fact_rules.iter().for_each(|rule| count(rule.severity));
        plan.unique_rules.iter().for_each(|rule| count(rule.severity));
    }

    suite.joins.iter().for_each(|rule| count(rule.severity));
    suite.groups.iter().for_each(|rule| count(rule.severity));
    suite.queries.iter().for_each(|rule| count(rule.severity));
    suite.require_any.iter().for_each(|rule| count(rule.severity));
    (errors, warnings, infos)
}

fn has_cross_phase_rules(suite: &CompiledSuite) -> bool {
    !suite.joins.is_empty()
        || !suite.groups.is_empty()
        || !suite.queries.is_empty()
        || !suite.require_any.is_empty()
        || suite
            .plans
            .iter()
            .any(|plan| !plan.unique_rules.is_empty() || plan.fact_rules.iter().any(|rule| rule.deferred))
}
