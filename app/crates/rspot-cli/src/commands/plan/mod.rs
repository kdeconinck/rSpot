// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Handler for the `rspot plan <def>` subcommand.
mod format;
#[cfg(test)]
mod tests;

use std::path::Path;
use std::process::ExitCode;

use rspot_ansi::{Color, Style};
use rspot_cmd::{ArgSpec, Command, CommandIo, CommandSpec, FlagSpec, ParsedArgs};
use rspot_core::{CrossEvalStep, Severity, format_define, format_file_set, format_pattern_decl};
use rspot_output::TreeNode;

use crate::commands::style::{format_severity_count, format_summary_footer};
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

    render_summary(&loaded.suite, opts.color, io);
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

    let title = bold.paint(&format!("Plan for {def_name}"), ctx.color);
    let pipeline = format!("Pipeline: {}", phases.join(if ctx.color { "  →  " } else { "  ->  " }));
    let intro = "Dry run: shows what will run without scanning any files.";
    let pad = if ctx.color { "  " } else { "" };
    let _ = writeln!(io.stdout, "{pad}{title}");
    let _ = writeln!(io.stdout, "{pad}{}", dim.paint(&pipeline, ctx.color));
    let _ = writeln!(io.stdout, "{pad}{}\n", dim.paint(intro, ctx.color));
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

    render_section(
        &root,
        "Loaded dependency-first so imported definitions are available to dependents.",
        color,
        io,
    );
}

fn render_definitions(suite: &CompiledSuite, color: bool, io: &mut CommandIo<'_>) {
    let header = Style::new().bold();
    let mut root = TreeNode::new(header.paint("Definitions", color));

    for def in &suite.defines {
        root = root.child(TreeNode::new(format_define(def)));
    }

    render_section(
        &root,
        "Reusable named expressions expanded inline before rules are evaluated.",
        color,
        io,
    );
}

fn render_file_sets(suite: &CompiledSuite, color: bool, io: &mut CommandIo<'_>) {
    let header = Style::new().bold();
    let mut root = TreeNode::new(header.paint("File sets", color));

    for file_set in &suite.file_sets {
        root = root.child(TreeNode::new(format_file_set(file_set)));
    }

    render_section(
        &root,
        "Named glob patterns reused by sources to select and exclude files.",
        color,
        io,
    );
}

fn render_patterns(suite: &CompiledSuite, color: bool, io: &mut CommandIo<'_>) {
    let header = Style::new().bold();
    let mut root = TreeNode::new(header.paint("Patterns", color));

    for decl in &suite.patterns {
        root = root.child(TreeNode::new(format_pattern_decl(decl)));
    }

    render_section(
        &root,
        "Reusable token patterns shared across sources and imported files.",
        color,
        io,
    );
}

fn render_extract_phase(ctx: &RenderCtx<'_>, io: &mut CommandIo<'_>) {
    let mut root = TreeNode::new(Style::new().bold().paint("1. Scan & extract", ctx.color));

    for plan in &ctx.suite.plans {
        root = root.child(build_extract_plan_node(plan, ctx));
    }

    render_section(
        &root,
        "Selects matching files, skips ignored syntax, extracts facts, and runs per-file rules.",
        ctx.color,
        io,
    );
}

fn build_extract_plan_node(plan: &rspot_core::SourcePlan, ctx: &RenderCtx<'_>) -> TreeNode {
    let name = ctx.suite.interner.resolve(plan.name);
    let dim = Style::new().fg(Color::BrightBlack);
    let label = if ctx.color {
        let source_style = Style::new().fg(Color::Cyan).bold();
        let globs = format!("({})", plan.includes.join(", "));

        format!("{}  {}", source_style.paint(name, true), dim.paint(&globs, true))
    } else {
        format!("{name}  ({})", plan.includes.join(", "))
    };
    let mut node = TreeNode::new(label);

    if let Some(file_set) = &plan.file_set {
        node = node.child(meta_node("from file set", file_set, ctx.color));
    }

    if !plan.excludes.is_empty() {
        node = node.child(meta_node("excluding", &plan.excludes.join(", "), ctx.color));
    }

    if !plan.presets.is_empty() {
        node = node.child(meta_node("presets", &plan.presets.join(", "), ctx.color));
    }

    if let Some(ignored) = format_ignored(plan) {
        node = node.child(meta_node("ignores", &ignored, ctx.color));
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

fn meta_node(label: &str, value: &str, color: bool) -> TreeNode {
    let key = Style::new().fg(Color::BrightBlack).paint(&format!("{label}:"), color);

    TreeNode::new(format!("{key} {value}"))
}

fn build_facts_node(name: &str, plan: &rspot_core::SourcePlan, ctx: &RenderCtx<'_>) -> Option<TreeNode> {
    if plan.facts.is_empty() {
        return None;
    }

    let heading = Style::new()
        .fg(Color::BrightBlack)
        .paint("facts (extracted from each file)", ctx.color);
    let mut facts_node = TreeNode::new(heading);

    for fact in &plan.facts {
        let fact_expansions =
            ctx.suite.expansions.iter().filter(|entry| {
                entry.kind == "fact" && entry.source.as_deref() == Some(name) && entry.owner == fact.name
            });
        let fact_node = attach_expansions(TreeNode::new(format_fact(fact)), fact_expansions, None, ctx.color);

        facts_node = facts_node.child(fact_node);
    }

    Some(facts_node)
}

fn build_per_file_rules_node(name: &str, plan: &rspot_core::SourcePlan, ctx: &RenderCtx<'_>) -> Option<TreeNode> {
    if plan.rules.is_empty() && plan.fact_rules.iter().all(|rule| rule.deferred) {
        return None;
    }

    let heading = Style::new()
        .fg(Color::BrightBlack)
        .paint("rules (checked per file)", ctx.color);
    let mut rules_node = TreeNode::new(heading);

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

    render_section(
        &root,
        "Builds derived facts and cross-fact fields in dependency order before later rules run.",
        ctx.color,
        io,
    );
}

fn build_cross_step_node(idx: usize, step: &CrossEvalStep, labels: &[String], ctx: &RenderCtx<'_>) -> TreeNode {
    let dim = Style::new().fg(Color::BrightBlack);
    let mut node = TreeNode::new(format!("{}. {}", idx + 1, labels[idx]));

    if let Some(deps) = ctx.suite.cross_plan.dependencies.get(idx) {
        for &dep in deps {
            let text = format!("runs after step {}. {}", dep + 1, labels[dep]);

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

    attach_expansions(node, step_expansions, None, ctx.color)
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

    render_section(
        &root,
        "Runs after all target files are scanned and derived facts are computed.",
        ctx.color,
        io,
    );
}

fn render_section(root: &TreeNode, subtitle: &str, color: bool, io: &mut CommandIo<'_>) {
    let rendered = render_tree(root, color);
    let dim = Style::new().fg(Color::BrightBlack);
    let pad = if color { "  " } else { "" };
    let mut lines = rendered.splitn(2, '\n');
    let heading = lines.next().unwrap_or_default();
    let _ = writeln!(io.stdout, "{heading}");
    let _ = writeln!(io.stdout, "{pad}{}", dim.paint(subtitle, color));

    if let Some(body) = lines.next() {
        let _ = writeln!(io.stdout, "\n{body}\n");
    } else {
        let _ = writeln!(io.stdout);
    }
}

fn render_tree(root: &TreeNode, color: bool) -> String {
    let expanded = expand_continuation_lines(&root.render());
    let spaced = insert_tree_spacers(&expanded);

    if !color {
        return spaced;
    }

    let dim = Style::new().fg(Color::BrightBlack);

    spaced
        .lines()
        .enumerate()
        .map(|(idx, line)| {
            if idx == 0 {
                return format!("  {line}");
            }

            let split = tree_prefix_len(line);
            let (prefix, rest) = line.split_at(split);

            format!("  {}{rest}", dim.paint(prefix, true))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// Prefixes embedded continuation lines with the owning node's branch continuation string.
fn expand_continuation_lines(rendered: &str) -> String {
    let mut lines = rendered.lines();
    let Some(first) = lines.next() else {
        return String::new();
    };

    let mut out = vec![first.to_string()];
    let mut cont_prefix = String::new();

    for line in lines {
        if let Some(next_prefix) = node_continuation_prefix(line) {
            cont_prefix = next_prefix;
            out.push(line.to_string());
        } else if line.is_empty() {
            out.push(cont_prefix.trim_end().to_string());
        } else {
            out.push(format!("{cont_prefix}{line}"));
        }
    }

    out.join("\n")
}

fn node_continuation_prefix(line: &str) -> Option<String> {
    let mut offset = 0;

    while let Some(rest) = line.get(offset..) {
        if rest.starts_with("│   ") {
            offset += "│   ".len();
        } else if rest.starts_with("    ") {
            offset += "    ".len();
        } else if rest.starts_with("├── ") {
            return Some(format!("{}│   ", &line[..offset]));
        } else if rest.starts_with("└── ") {
            return Some(format!("{}    ", &line[..offset]));
        } else {
            return None;
        }
    }

    None
}

// Inserts a blank continuation line before or after any multi-line sibling so blocks breathe
// while flat lists of single-line items stay compact.
fn insert_tree_spacers(rendered: &str) -> String {
    let lines: Vec<&str> = rendered.lines().collect();

    if lines.len() <= 1 {
        return rendered.to_string();
    }

    let is_node: Vec<bool> = lines
        .iter()
        .enumerate()
        .map(|(idx, line)| idx == 0 || node_continuation_prefix(line).is_some())
        .collect();
    let mut depths = Vec::with_capacity(lines.len());
    let mut last_node_depth = 0;

    for (idx, line) in lines.iter().enumerate() {
        if is_node[idx] {
            last_node_depth = tree_depth(idx, line);
            depths.push(last_node_depth);
        } else {
            depths.push(last_node_depth + 1);
        }
    }

    let mut output = vec![lines[0].to_string()];
    let mut prev_state: Vec<Option<bool>> = Vec::new();

    for idx in 1..lines.len() {
        if !is_node[idx] {
            output.push(lines[idx].to_string());
            continue;
        }

        let depth = depths[idx];
        let has_children = idx + 1 < lines.len() && depths[idx + 1] > depth;

        if prev_state.len() <= depth {
            prev_state.resize(depth + 1, None);
        }

        if let Some(prev_multiline) = prev_state[depth]
            && (prev_multiline || has_children)
        {
            output.push(spacer_prefix(lines[idx]));
        }

        output.push(lines[idx].to_string());
        prev_state[depth] = Some(has_children);
        prev_state.truncate(depth + 1);
    }

    output.join("\n")
}

fn tree_depth(idx: usize, line: &str) -> usize {
    if idx == 0 {
        return 0;
    }

    let mut offset = 0;
    let mut depth = 1;

    while let Some(rest) = line.get(offset..) {
        if rest.starts_with("│   ") {
            offset += "│   ".len();
            depth += 1;
        } else if rest.starts_with("    ") {
            offset += "    ".len();
            depth += 1;
        } else {
            break;
        }
    }

    depth
}

fn spacer_prefix(line: &str) -> String {
    let mut offset = 0;

    while let Some(rest) = line.get(offset..) {
        if rest.starts_with("│   ") {
            offset += "│   ".len();
        } else if rest.starts_with("    ") {
            offset += "    ".len();
        } else {
            break;
        }
    }

    format!("{}│", &line[..offset])
}

fn tree_prefix_len(line: &str) -> usize {
    let mut offset = 0;

    while let Some(rest) = line.get(offset..) {
        if rest.starts_with("│   ") {
            offset += "│   ".len();
        } else if rest.starts_with("    ") {
            offset += "    ".len();
        } else if rest.starts_with("├── ") {
            return offset + "├── ".len();
        } else if rest.starts_with("└── ") {
            return offset + "└── ".len();
        } else if rest == "│" {
            return offset + "│".len();
        } else {
            break;
        }
    }

    offset
}

fn render_summary(suite: &CompiledSuite, color: bool, io: &mut CommandIo<'_>) {
    let _ = writeln!(io.stdout, "{}", format_plan_summary(suite, color));
}

fn format_plan_summary(suite: &CompiledSuite, color: bool) -> String {
    let (errors, warnings, infos) = count_suite_severities(suite);
    let mut metrics = collect_summary_metrics(suite);

    if !color {
        let total_rules = errors + warnings + infos;

        metrics.push(format_rule_totals(total_rules, errors, warnings, infos));

        return format!("Summary: {}.", metrics.join(", "));
    }

    let title = format!(
        "{} {}",
        Style::new().bold().fg(Color::Green).paint("✓", true),
        Style::new().bold().fg(Color::Green).paint("Summary", true)
    );
    let mut items = vec![
        format_severity_count(
            errors,
            if errors == 1 { "error" } else { "errors" },
            Severity::Error,
            true,
        ),
        format_severity_count(
            warnings,
            if warnings == 1 { "warning" } else { "warnings" },
            Severity::Warn,
            true,
        ),
        format_severity_count(infos, "info", Severity::Info, true),
    ];

    items.extend(metrics);

    format_summary_footer(&title, &items)
}

fn collect_summary_metrics(suite: &CompiledSuite) -> Vec<String> {
    let sources = suite.plans.len();
    let facts: usize = suite.plans.iter().map(|plan| plan.facts.len()).sum();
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

    parts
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
