// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Handler for the `rspot plan <def>` subcommand.
use std::path::Path;
use std::process::ExitCode;

use rspot_ansi::{Color, Style};
use rspot_cmd::{ArgSpec, Command, CommandIo, CommandSpec, FlagSpec, ParsedArgs};
use rspot_core::{CrossEvalStep, DerivedJoinKind, DerivedRule, JoinRelation, SourcePlan};
use rspot_output::TreeNode;

use crate::definition::{CompiledSuite, ImportRecord, load_definition};

/// Displays the lowered definition plan: imports, presets, sources, topological cross-fact order, and rules.
pub struct PlanCommand;

impl Command for PlanCommand {
    fn spec(&self) -> CommandSpec {
        CommandSpec::new("plan", "Inspect the lowered definition plan and dependency order.")
            .arg(ArgSpec::required("def", "Path to the .rspot definition file."))
            .flag(FlagSpec::flag("no-color", "Disable ANSI color output.").short('n'))
    }

    fn run(&self, args: &ParsedArgs, io: &mut CommandIo<'_>) -> ExitCode {
        let color = io.color && !args.has_flag("no-color");
        io.color = color;
        let def_path = Path::new(&args.positionals()[0]);

        let loaded = match load_definition(def_path) {
            Ok(loaded) => loaded,
            Err(message) => {
                io.write_error(&message);

                return ExitCode::FAILURE;
            }
        };

        render_imports(&loaded.imports, color, io);
        render_sources(&loaded.suite, color, io);
        render_cross_plan(&loaded.suite, color, io);
        render_top_level_rules(&loaded.suite, color, io);

        let _ = writeln!(
            io.stdout,
            "Planned {} source(s), {} cross-fact step(s), {} join(s), {} group(s), {} query rule(s).",
            loaded.suite.plans.len(),
            loaded.suite.cross_plan.steps.len(),
            loaded.suite.joins.len(),
            loaded.suite.groups.len(),
            loaded.suite.queries.len(),
        );

        ExitCode::SUCCESS
    }
}

fn render_imports(imports: &[ImportRecord], color: bool, io: &mut CommandIo<'_>) {
    let header = Style::new().bold();
    let dim = Style::new().fg(Color::BrightBlack);
    let mut root = TreeNode::new(header.paint("Imports (load order)", color));

    for (idx, record) in imports.iter().enumerate() {
        let mut node = TreeNode::new(format!("{}. {}", idx + 1, record.path));
        for target in &record.imports {
            node = node.child(TreeNode::new(dim.paint(&format!("import \"{target}\""), color)));
        }
        root = root.child(node);
    }

    let _ = writeln!(io.stdout, "{}\n", root.render());
}

fn render_sources(suite: &CompiledSuite, color: bool, io: &mut CommandIo<'_>) {
    let header = Style::new().bold();
    let name_style = Style::new().fg(Color::Cyan);
    let mut root = TreeNode::new(header.paint("Sources", color));

    for plan in &suite.plans {
        let name = suite.interner.resolve(plan.name);
        let mut node = TreeNode::new(name_style.paint(name, color));
        node = node.child(TreeNode::new(format!("from: {}", plan.includes.join(", "))));

        if !plan.excludes.is_empty() {
            node = node.child(TreeNode::new(format!("excluding: {}", plan.excludes.join(", "))));
        }

        if !plan.presets.is_empty() {
            node = node.child(TreeNode::new(format!("presets: {}", plan.presets.join(", "))));
        }

        node = node.child(TreeNode::new(format!(
            "ignore: {} comment(s), {} string(s), {} interpolation(s)",
            plan.comments.len(),
            plan.strings.len(),
            plan.interpolations.len()
        )));
        node = node.child(TreeNode::new(format!(
            "declarations: {} token(s), {} pattern(s), {} fact(s)",
            plan.tokens.len(),
            plan.patterns.len(),
            plan.facts.len()
        )));
        node = node.child(TreeNode::new(format!(
            "rules: {} forbid, {} for each, {} unique",
            plan.rules.len(),
            plan.fact_rules.len(),
            plan.unique_rules.len()
        )));

        root = root.child(node);
    }

    let _ = writeln!(io.stdout, "{}\n", root.render());
}

fn render_cross_plan(suite: &CompiledSuite, color: bool, io: &mut CommandIo<'_>) {
    if suite.cross_plan.is_empty() {
        return;
    }

    let header = Style::new().bold();
    let dim = Style::new().fg(Color::BrightBlack);
    let labels: Vec<String> = suite
        .cross_plan
        .steps
        .iter()
        .map(|step| format_cross_step(step, &suite.plans, &suite.derives))
        .collect();
    let mut root = TreeNode::new(header.paint("Cross-fact plan (topological order)", color));

    for (idx, label) in labels.iter().enumerate() {
        let mut node = TreeNode::new(format!("{}. {label}", idx + 1));
        if let Some(deps) = suite.cross_plan.dependencies.get(idx) {
            for &dep in deps {
                let text = format!("depends on {}. {}", dep + 1, labels[dep]);
                node = node.child(TreeNode::new(dim.paint(&text, color)));
            }
        }
        root = root.child(node);
    }

    let _ = writeln!(io.stdout, "{}\n", root.render());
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
            let base = match rule.kind {
                DerivedJoinKind::Transitive => {
                    let depth = rule
                        .max_depth
                        .map_or_else(String::new, |limit| format!(" max depth {limit}"));
                    format!(
                        "derive {}.{} from {}.{} transitive as {}{depth}",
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
                        "derive {}.{} from {}.{} {join} {}.{} as {}",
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

fn render_top_level_rules(suite: &CompiledSuite, color: bool, io: &mut CommandIo<'_>) {
    if suite.joins.is_empty() && suite.groups.is_empty() && suite.queries.is_empty() {
        return;
    }

    let header = Style::new().bold();
    let mut root = TreeNode::new(header.paint("Top-level rules", color));

    for rule in &suite.joins {
        let name = suite.interner.resolve(rule.id);
        let rel = relation_label(rule.relation);
        let suffix = if rule.exemptions.is_empty() {
            String::new()
        } else {
            format!(" ({} unless)", rule.exemptions.len())
        };
        root = root.child(TreeNode::new(format!(
            "{} {name}: {}.{} {rel} {}.{}{suffix}",
            rule.kind_label(),
            rule.left_source,
            rule.left_fact,
            rule.right_source,
            rule.right_fact
        )));
    }

    for rule in &suite.groups {
        let name = suite.interner.resolve(rule.id);
        root = root.child(TreeNode::new(format!(
            "group {name}: {}.{} by ({})",
            rule.target_source,
            rule.target_fact,
            rule.by.join(", ")
        )));
    }

    for rule in &suite.queries {
        let name = suite.interner.resolve(rule.id);
        root = root.child(TreeNode::new(format!(
            "for each {name}: {} in {}.{}",
            rule.var, rule.source, rule.fact
        )));
    }

    let _ = writeln!(io.stdout, "{}\n", root.render());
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

trait JoinKindLabel {
    fn kind_label(&self) -> &'static str;
}

impl JoinKindLabel for rspot_core::JoinRule {
    fn kind_label(&self) -> &'static str {
        match self.kind {
            rspot_core::JoinKind::Require => "require",
            rspot_core::JoinKind::Forbid => "forbid",
        }
    }
}
