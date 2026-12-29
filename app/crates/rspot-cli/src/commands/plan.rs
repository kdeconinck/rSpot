// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Handler for the `rspot plan <def>` subcommand.
use std::path::Path;
use std::process::ExitCode;

use rspot_ansi::{Color, Style};
use rspot_cmd::{ArgSpec, Command, CommandIo, CommandSpec, FlagSpec, ParsedArgs};
use rspot_core::{
    CommentSpec, CrossEvalStep, DefineExpansion, DerivedJoinKind, DerivedRule, FactDef, FactRule, ForbidRule,
    JoinExemption, JoinKind, JoinRelation, JoinRule, MessageTemplate, Severity, SourcePlan, UniqueRule, format_define,
    format_file_set,
};
use rspot_output::TreeNode;

use crate::definition::{CompiledSuite, ImportRecord, load_definition};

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

        let ctx = RenderCtx {
            suite: &loaded.suite,
            color,
            verbose,
        };
        let has_cross = !loaded.suite.cross_plan.is_empty();
        let has_phase_three = has_cross_phase_rules(&loaded.suite);

        render_header(&def_path.display().to_string(), has_cross, has_phase_three, &ctx, io);
        if loaded.imports.len() > 1 {
            render_imports(&loaded.imports, color, io);
        }
        if !loaded.suite.defines.is_empty() {
            render_definitions(&loaded.suite, color, io);
        }
        if !loaded.suite.file_sets.is_empty() {
            render_file_sets(&loaded.suite, color, io);
        }

        render_extract_phase(&ctx, io);
        let mut step = 2;
        if has_cross {
            render_cross_phase(step, &ctx, io);
            step += 1;
        }
        if has_phase_three {
            render_cross_rules_phase(step, &ctx, io);
        }

        render_summary(&loaded.suite, io);

        ExitCode::SUCCESS
    }
}

struct RenderCtx<'a> {
    suite: &'a CompiledSuite,
    color: bool,
    verbose: bool,
}

fn render_header(def_name: &str, has_cross: bool, has_rules: bool, ctx: &RenderCtx<'_>, io: &mut CommandIo<'_>) {
    let bold = Style::new().bold();
    let dim = Style::new().fg(Color::BrightBlack);
    let mut phases = vec!["1. Scan & extract"];
    let mut next = 2;
    if has_cross {
        phases.push(if next == 2 {
            "2. Derive & compute"
        } else {
            "3. Derive & compute"
        });
        next += 1;
    }
    if has_rules {
        phases.push(if next == 2 {
            "2. Cross-file rules"
        } else {
            "3. Cross-file rules"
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

fn attach_expansions<'a>(
    mut node: TreeNode,
    expansions: impl IntoIterator<Item = &'a DefineExpansion>,
    prefix: &str,
    color: bool,
) -> TreeNode {
    let dim = Style::new().fg(Color::BrightBlack);
    for entry in expansions {
        let label = match &entry.field {
            Some(field) => format!("{prefix} {field}: {} => {}", entry.original, entry.expanded),
            None => format!("{prefix}: {} => {}", entry.original, entry.expanded),
        };
        node = node.child(TreeNode::new(dim.paint(&label, color)));
    }
    node
}

fn render_extract_phase(ctx: &RenderCtx<'_>, io: &mut CommandIo<'_>) {
    let header = Style::new().bold();
    let cyan = Style::new().fg(Color::Cyan);
    let dim = Style::new().fg(Color::BrightBlack);
    let mut root = TreeNode::new(header.paint("1. Scan & extract", ctx.color));

    for plan in &ctx.suite.plans {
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
        if !plan.facts.is_empty() {
            let mut facts_node = TreeNode::new("facts".to_string());
            for fact in &plan.facts {
                let fact_expansions = ctx.suite.expansions.iter().filter(|entry| {
                    entry.kind == "fact" && entry.source.as_deref() == Some(name) && entry.owner == fact.name
                });
                let fact_node =
                    attach_expansions(TreeNode::new(format_fact(fact)), fact_expansions, "expanded", ctx.color);
                facts_node = facts_node.child(fact_node);
            }
            node = node.child(facts_node);
        }

        let per_file_fact_rules: Vec<&FactRule> = plan.fact_rules.iter().filter(|rule| !rule.deferred).collect();
        if !plan.rules.is_empty() || !per_file_fact_rules.is_empty() {
            let mut rules_node = TreeNode::new("rules (per file)".to_string());
            for rule in &plan.rules {
                rules_node = rules_node.child(build_forbid_node(name, rule, ctx));
            }
            for rule in per_file_fact_rules {
                rules_node = rules_node.child(build_fact_rule_node(name, rule, ctx, false));
            }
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

        root = root.child(node);
    }

    let _ = writeln!(io.stdout, "{}\n", root.render());
}

fn render_cross_phase(step_num: usize, ctx: &RenderCtx<'_>, io: &mut CommandIo<'_>) {
    let header = Style::new().bold();
    let dim = Style::new().fg(Color::BrightBlack);
    let labels: Vec<String> = ctx
        .suite
        .cross_plan
        .steps
        .iter()
        .map(|step| format_cross_step(step, &ctx.suite.plans, &ctx.suite.derives))
        .collect();
    let title = format!("{step_num}. Derive & compute (topological order)");
    let mut root = TreeNode::new(header.paint(&title, ctx.color));

    for (idx, step) in ctx.suite.cross_plan.steps.iter().enumerate() {
        let mut node = TreeNode::new(format!("{}. {}", idx + 1, labels[idx]));
        if let Some(deps) = ctx.suite.cross_plan.dependencies.get(idx) {
            for &dep in deps {
                let text = format!("after {}. {}", dep + 1, labels[dep]);
                node = node.child(TreeNode::new(dim.paint(&text, ctx.color)));
            }
        }
        let reason = cross_step_reason(step, &ctx.suite.derives);
        node = node.child(TreeNode::new(dim.paint(&format!("why: {reason}"), ctx.color)));
        let step_expansions = ctx.suite.expansions.iter().filter(|entry| match step {
            CrossEvalStep::FactField {
                source,
                fact,
                source_index,
                fact_index,
                field_index,
            } => {
                let field = &ctx.suite.plans[*source_index].facts[*fact_index].deferred_computed[*field_index].name;
                entry.kind == "fact"
                    && entry.source.as_deref() == Some(source.as_str())
                    && entry.owner == *fact
                    && entry.field.as_deref() == Some(field.as_str())
            }
            CrossEvalStep::Derive(derive_idx) => {
                let rule = &ctx.suite.derives[*derive_idx];
                let owner = format!("{}.{}", rule.output_source, rule.output_fact);
                entry.kind == "derive" && entry.owner == owner
            }
        });
        node = attach_expansions(node, step_expansions, "expanded", ctx.color);
        root = root.child(node);
    }

    let _ = writeln!(io.stdout, "{}\n", root.render());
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
        let name = ctx.suite.interner.resolve(rule.id);
        let counts = if rule.counts.is_empty() {
            String::new()
        } else {
            let list: Vec<&str> = rule.counts.iter().map(|entry| entry.key.as_str()).collect();
            format!(" [{}]", list.join(", "))
        };
        let label = format!(
            "{}  {}  group {}.{} by ({}){counts}{}",
            severity_badge(rule.severity, ctx.color),
            name,
            rule.target_source,
            rule.target_fact,
            rule.by.join(", "),
            format_tags(&rule.tags)
        );
        let node = attach_why(TreeNode::new(label), rule.why.as_ref(), ctx.color);
        let group_expansions = ctx
            .suite
            .expansions
            .iter()
            .filter(|entry| entry.kind == "group" && entry.owner == name);
        root = root.child(attach_expansions(node, group_expansions, "expanded", ctx.color));
    }
    for rule in &ctx.suite.queries {
        let name = ctx.suite.interner.resolve(rule.id);
        let filter = if rule.filter.is_some() { " (where)" } else { "" };
        let label = format!(
            "{}  {}  for each {} in {}.{}{filter}{}",
            severity_badge(rule.severity, ctx.color),
            name,
            rule.var,
            rule.source,
            rule.fact,
            format_tags(&rule.tags)
        );
        let node = attach_why(TreeNode::new(label), rule.why.as_ref(), ctx.color);
        let query_expansions = ctx
            .suite
            .expansions
            .iter()
            .filter(|entry| entry.kind == "query" && entry.owner == name);
        root = root.child(attach_expansions(node, query_expansions, "expanded", ctx.color));
    }
    for rule in &ctx.suite.require_any {
        let name = ctx.suite.interner.resolve(rule.id);
        let label = format!(
            "{}  {}  require any {}.{}{}",
            severity_badge(rule.severity, ctx.color),
            name,
            rule.source,
            rule.fact,
            format_tags(&rule.tags)
        );
        root = root.child(attach_why(TreeNode::new(label), rule.why.as_ref(), ctx.color));
    }

    let _ = writeln!(io.stdout, "{}\n", root.render());
}

fn render_summary(suite: &CompiledSuite, io: &mut CommandIo<'_>) {
    let sources = suite.plans.len();
    let facts: usize = suite.plans.iter().map(|plan| plan.facts.len()).sum();
    let mut errors = 0usize;
    let mut warnings = 0usize;
    let mut infos = 0usize;
    let mut count_sev = |sev: Severity| match sev {
        Severity::Error => errors += 1,
        Severity::Warn => warnings += 1,
        Severity::Info => infos += 1,
    };
    for plan in &suite.plans {
        plan.rules.iter().for_each(|rule| count_sev(rule.severity));
        plan.fact_rules.iter().for_each(|rule| count_sev(rule.severity));
        plan.unique_rules.iter().for_each(|rule| count_sev(rule.severity));
    }
    suite.joins.iter().for_each(|rule| count_sev(rule.severity));
    suite.groups.iter().for_each(|rule| count_sev(rule.severity));
    suite.queries.iter().for_each(|rule| count_sev(rule.severity));
    suite.require_any.iter().for_each(|rule| count_sev(rule.severity));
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
    parts.push(format_rule_totals(total_rules, errors, warnings, infos));
    let _ = writeln!(io.stdout, "Summary: {}.", parts.join(", "));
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

fn build_forbid_node(source_name: &str, rule: &ForbidRule, ctx: &RenderCtx<'_>) -> TreeNode {
    let name = ctx.suite.interner.resolve(rule.id);
    let mut details = vec!["forbid pattern".to_string()];
    if rule.filter.is_some() {
        details.push("(where)".to_string());
    }
    if let Some(capture) = &rule.report {
        details.push(format!("report {capture}"));
    }
    let label = format!(
        "{}  {}  {}{}{}",
        severity_badge(rule.severity, ctx.color),
        name,
        details.join(" "),
        format_tags(&rule.tags),
        format_excludes(&rule.excludes),
    );
    let node = attach_why(TreeNode::new(label), rule.why.as_ref(), ctx.color);
    let expansions =
        ctx.suite.expansions.iter().filter(|entry| {
            entry.kind == "forbid" && entry.source.as_deref() == Some(source_name) && entry.owner == name
        });
    attach_expansions(node, expansions, "expanded", ctx.color)
}

fn build_fact_rule_node(source_name: &str, rule: &FactRule, ctx: &RenderCtx<'_>, deferred: bool) -> TreeNode {
    let name = ctx.suite.interner.resolve(rule.id);
    let filter = if rule.filter.is_some() { " (where)" } else { "" };
    let timing = if deferred { " [after derive/compute]" } else { "" };
    let label = format!(
        "{}  {}  for each {} in {}{filter}{timing}{}{}",
        severity_badge(rule.severity, ctx.color),
        name,
        rule.var,
        rule.fact_name,
        format_tags(&rule.tags),
        format_excludes(&rule.excludes)
    );
    let node = attach_why(TreeNode::new(label), rule.why.as_ref(), ctx.color);
    let expansions = ctx.suite.expansions.iter().filter(|entry| {
        entry.kind == "fact_rule" && entry.source.as_deref() == Some(source_name) && entry.owner == name
    });
    attach_expansions(node, expansions, "expanded", ctx.color)
}

fn build_unique_node(source_name: &str, rule: &UniqueRule, ctx: &RenderCtx<'_>) -> TreeNode {
    let name = ctx.suite.interner.resolve(rule.id);
    let label = format!(
        "{}  {}  unique {source_name}.{} by ({}){}{}",
        severity_badge(rule.severity, ctx.color),
        name,
        rule.fact_name,
        rule.keys.join(", "),
        format_tags(&rule.tags),
        format_excludes(&rule.excludes)
    );
    attach_why(TreeNode::new(label), rule.why.as_ref(), ctx.color)
}

fn build_join_node(rule: &JoinRule, ctx: &RenderCtx<'_>) -> TreeNode {
    let name = ctx.suite.interner.resolve(rule.id);
    let kind = match rule.kind {
        JoinKind::Require => "require",
        JoinKind::Forbid => "forbid",
    };
    let on = if rule.on.is_empty() {
        String::new()
    } else {
        format!(" on ({})", rule.on.join(", "))
    };
    let label = format!(
        "{}  {}  {kind} {}.{} {} {}.{}{on}{}",
        severity_badge(rule.severity, ctx.color),
        name,
        rule.left_source,
        rule.left_fact,
        relation_label(rule.relation),
        rule.right_source,
        rule.right_fact,
        format_tags(&rule.tags)
    );
    let mut node = TreeNode::new(label);
    for exemption in &rule.exemptions {
        node = node.child(TreeNode::new(format_exemption(exemption)));
    }
    let node = attach_why(node, rule.why.as_ref(), ctx.color);
    let expansions = ctx
        .suite
        .expansions
        .iter()
        .filter(|entry| entry.kind == "join" && entry.owner == name);
    attach_expansions(node, expansions, "expanded unless", ctx.color)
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

fn format_ignored(plan: &SourcePlan) -> Option<String> {
    let mut parts = Vec::new();
    if !plan.comments.is_empty() {
        let markers: Vec<String> = plan
            .comments
            .iter()
            .map(|spec| match spec {
                CommentSpec::Line { prefix } => prefix.clone(),
                CommentSpec::Block { start, end } => format!("{start}...{end}"),
            })
            .collect();
        parts.push(format!("comments ({})", markers.join(", ")));
    }
    if !plan.strings.is_empty() {
        let markers: Vec<String> = plan
            .strings
            .iter()
            .map(|spec| {
                if spec.start == spec.end {
                    spec.start.clone()
                } else {
                    format!("{}...{}", spec.start, spec.end)
                }
            })
            .collect();
        parts.push(format!("strings ({})", markers.join(", ")));
    }
    if !plan.interpolations.is_empty() {
        parts.push(plural(plan.interpolations.len(), "interpolation", "interpolations"));
    }
    if parts.is_empty() { None } else { Some(parts.join(", ")) }
}

fn format_fact(fact: &FactDef) -> String {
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

fn format_cross_step(step: &CrossEvalStep, plans: &[SourcePlan], derives: &[DerivedRule]) -> String {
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
        CrossEvalStep::Derive(idx) => {
            let rule = &derives[*idx];
            let on = if rule.on.is_empty() {
                String::new()
            } else {
                let pairs: Vec<String> = rule
                    .on
                    .iter()
                    .map(|pair| format!("{} == {}", pair.left, pair.right))
                    .collect();
                format!(" on ({})", pairs.join(", "))
            };
            let base = match rule.kind {
                DerivedJoinKind::Transitive => {
                    let depth = rule
                        .max_depth
                        .map_or_else(String::new, |limit| format!(" max depth {limit}"));
                    format!(
                        "derive {}.{} from {}.{} transitive{on} as {}{depth}",
                        rule.output_source, rule.output_fact, rule.left_source, rule.left_fact, rule.alias
                    )
                }
                DerivedJoinKind::Union => {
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
                DerivedJoinKind::Inner | DerivedJoinKind::Left => {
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
            };
            if rule.filter.is_some() {
                format!("{base} (where)")
            } else {
                base
            }
        }
    }
}

fn cross_step_reason(step: &CrossEvalStep, derives: &[DerivedRule]) -> String {
    match step {
        CrossEvalStep::FactField { .. } => {
            "Computes a field that references other facts, before rules depending on it run.".to_string()
        }
        CrossEvalStep::Derive(idx) => {
            let rule = &derives[*idx];
            match rule.kind {
                DerivedJoinKind::Transitive => match rule.max_depth {
                    Some(limit) => {
                        format!("Follows linked facts up to {limit} hop(s) so rules can query reachability.")
                    }
                    None => {
                        "Follows linked facts transitively (cycle-safe) so rules can query reachability.".to_string()
                    }
                },
                DerivedJoinKind::Union => {
                    "Combines facts with matching fields from all input sources without deduplication.".to_string()
                }
                DerivedJoinKind::Left => {
                    "Keeps every left fact and attaches matching right facts when present.".to_string()
                }
                DerivedJoinKind::Inner => {
                    "Joins matching facts into a derived fact before downstream rules run.".to_string()
                }
            }
        }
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

fn format_rule_totals(total: usize, errors: usize, warnings: usize, infos: usize) -> String {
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

fn plural(count: usize, singular: &str, plural: &str) -> String {
    if count == 1 {
        format!("{count} {singular}")
    } else {
        format!("{count} {plural}")
    }
}

fn severity_badge(severity: Severity, color: bool) -> String {
    match severity {
        Severity::Error => Style::new().fg(Color::Red).bold().paint("error", color),
        Severity::Warn => Style::new().fg(Color::Yellow).paint("warn ", color),
        Severity::Info => Style::new().fg(Color::Blue).paint("info ", color),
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
