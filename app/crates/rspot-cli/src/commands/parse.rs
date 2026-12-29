// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Handler for the `rspot parse <def> <file>` subcommand.
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use rspot_ansi::{Color, Style};
use rspot_cmd::{ArgSpec, Command, CommandIo, CommandSpec, FlagSpec, ParsedArgs};
use rspot_core::{
    Interner, MatchedStep, ParseTrace, SourceFile, SourcePlan, SourceTable, Span, TracedFactMatch, TracedRuleMatch,
    parse_source_trace,
};

use rspot_output::TreeNode;

use crate::definition::load_definition;
use crate::format::{escape_preview, format_pattern};

/// Prints matched `forbid` and `fact` pattern trees, captures, `where` outcomes, and skipped counts for a file.
pub struct ParseCommand;

impl Command for ParseCommand {
    fn spec(&self) -> CommandSpec {
        CommandSpec::new("parse", "Inspect matched pattern trees and skipped counts for a file.")
            .arg(ArgSpec::required("def", "Path to the .rspot definition file."))
            .arg(ArgSpec::required("file", "Target file to parse."))
            .flag(FlagSpec::flag("no-color", "Disable ANSI color output.").short('n'))
    }

    fn run(&self, args: &ParsedArgs, io: &mut CommandIo<'_>) -> ExitCode {
        let color = io.color && !args.has_flag("no-color");

        io.color = color;
        let def_path = Path::new(&args.positionals()[0]);
        let target_path = Path::new(&args.positionals()[1]);

        let loaded = match load_definition(def_path) {
            Ok(loaded) => loaded,
            Err(message) => {
                io.write_error(&message);

                return ExitCode::FAILURE;
            }
        };

        let content = match fs::read_to_string(target_path) {
            Ok(text) => text,
            Err(err) => {
                io.write_error(&format!("Cannot read '{}': {err}.", target_path.display()));

                return ExitCode::FAILURE;
            }
        };

        let suite = loaded.suite;
        let display_path = target_path.to_string_lossy().replace('\\', "/");
        let mut sources = SourceTable::new();
        let source_id = sources.add(display_path.clone(), content);
        let file = sources.get(source_id);
        let plans = suite.matching_plans(&display_path);

        if plans.is_empty() {
            io.write_error(&format!("No source block matches '{display_path}'."));

            return ExitCode::FAILURE;
        }

        let header_mode = if plans.len() > 1 {
            HeaderMode::Show
        } else {
            HeaderMode::Hide
        };

        for (index, plan) in plans.into_iter().enumerate() {
            let ctx = ParseRenderCtx {
                file,
                plan,
                interner: &suite.interner,
                color,
            };

            if !parse_file_with_plan(&ctx, header_mode, index, io) {
                return ExitCode::FAILURE;
            }
        }

        ExitCode::SUCCESS
    }
}

#[derive(Clone, Copy)]
enum HeaderMode {
    Hide,
    Show,
}

struct ParseRenderCtx<'a> {
    file: &'a SourceFile,
    plan: &'a SourcePlan,
    interner: &'a Interner,
    color: bool,
}

fn parse_file_with_plan(
    ctx: &ParseRenderCtx<'_>,
    header_mode: HeaderMode,
    index: usize,
    io: &mut CommandIo<'_>,
) -> bool {
    let trace = match parse_source_trace(ctx.plan, ctx.file) {
        Ok(trace) => trace,
        Err(errors) => {
            write_parse_errors(ctx.file, ctx.interner, errors, io);

            return false;
        }
    };

    if matches!(header_mode, HeaderMode::Show) {
        if index > 0 {
            let _ = writeln!(io.stdout);
        }

        let _ = writeln!(io.stdout, "Source {}:", ctx.interner.resolve(ctx.plan.name));
    }

    render_trace(ctx, &trace, io);

    true
}

fn write_parse_errors(
    file: &SourceFile,
    interner: &Interner,
    errors: Vec<rspot_core::EvalError>,
    io: &mut CommandIo<'_>,
) {
    for err in errors {
        let pos = file.position(err.span.start);
        let subject = err.display_subject(interner);

        io.write_error(&format!(
            "{}@{}:{}: {subject}: {}",
            err.file_path, pos.line, pos.column, err.message
        ));
    }
}

fn render_trace(ctx: &ParseRenderCtx<'_>, trace: &ParseTrace, io: &mut CommandIo<'_>) {
    let mut skipped_tokens = 0usize;
    let mut active_rules = 0usize;

    for matched in &trace.rules {
        if matched.where_passed != Some(false) {
            active_rules += 1;
        }

        skipped_tokens += count_skipped_tokens(&matched.steps);
        let tree = build_rule_tree(ctx, matched);
        let _ = writeln!(io.stdout, "{}\n", tree.render());
    }

    for fact in &trace.facts {
        skipped_tokens += count_skipped_tokens(&fact.steps);
        let tree = build_fact_tree(ctx, fact);
        let _ = writeln!(io.stdout, "{}\n", tree.render());
    }

    let rejected = trace.rules.len() - active_rules;
    let summary_suffix = if rejected > 0 {
        format!(" ({rejected} filtered by where)")
    } else {
        String::new()
    };

    let fact_suffix = if trace.facts.is_empty() {
        String::new()
    } else {
        format!(", {} fact match(es)", trace.facts.len())
    };

    let _ = writeln!(
        io.stdout,
        "Parsed {}: {active_rules} match(es){summary_suffix}{fact_suffix}, {} token(s) skipped, {} unknown span(s).",
        ctx.file.path(),
        skipped_tokens,
        trace.stream.unknown_spans().len()
    );
}

fn count_skipped_tokens(steps: &[MatchedStep]) -> usize {
    steps
        .iter()
        .map(|step| match step {
            MatchedStep::Skipped { token_count, .. } => *token_count,
            MatchedStep::Token { .. } => 0,
        })
        .sum()
}

fn build_rule_tree(ctx: &ParseRenderCtx<'_>, matched: &TracedRuleMatch) -> TreeNode {
    let mut root = TreeNode::new(rule_tree_label(ctx.file, matched, ctx.interner, ctx.color));

    if let Some(capture) = &matched.report_capture {
        root = root.child(TreeNode::new(format!(
            "report {capture} (outer {}..{})",
            matched.outer_span.start, matched.outer_span.end
        )));
    }

    root = append_captures(root, ctx.file, &matched.captures, ctx.color);

    append_steps(root, ctx, &matched.steps)
}

fn rule_tree_label(file: &SourceFile, matched: &TracedRuleMatch, interner: &Interner, color: bool) -> String {
    let header_style = Style::new().bold();
    let dim_style = Style::new().fg(Color::BrightBlack);
    let pos = file.position(matched.span.start);
    let rule_name = interner.resolve(matched.rule_id);
    let mut tags = Vec::new();

    if matched.is_inner {
        tags.push("inner");
    }

    match matched.where_passed {
        Some(true) => tags.push("where: pass"),
        Some(false) => tags.push("where: fail"),
        None => {}
    }
    let tag_text = if tags.is_empty() {
        String::new()
    } else {
        format!(" {}", dim_style.paint(&format!("[{}]", tags.join(", ")), color))
    };

    format!(
        "{} ({}) {}@{}:{} [{}..{}]{tag_text}",
        header_style.paint(rule_name, color),
        matched.severity,
        file.path(),
        pos.line,
        pos.column,
        matched.span.start,
        matched.span.end
    )
}

fn build_fact_tree(ctx: &ParseRenderCtx<'_>, matched: &TracedFactMatch) -> TreeNode {
    let header_style = Style::new().bold();
    let dim_style = Style::new().fg(Color::BrightBlack);
    let pos = ctx.file.position(matched.span.start);
    let tag = if matched.is_inner { " (inner)" } else { "" };
    let label = format!(
        "{} {} {}@{}:{} [{}..{}]",
        dim_style.paint("fact", ctx.color),
        header_style.paint(&matched.fact_name, ctx.color),
        format_args!("{}{tag}", ctx.file.path()),
        pos.line,
        pos.column,
        matched.span.start,
        matched.span.end
    );

    let root = TreeNode::new(label);
    let root = append_captures(root, ctx.file, &matched.captures, ctx.color);

    append_steps(root, ctx, &matched.steps)
}

fn append_captures(mut root: TreeNode, file: &SourceFile, captures: &BTreeMap<String, Span>, color: bool) -> TreeNode {
    let capture_style = Style::new().fg(Color::Green);

    for (name, span) in captures {
        let preview = escape_preview(span.slice(file.text()));
        let text = format!(
            "{} {}..{} \"{preview}\"",
            capture_style.paint(&format!("capture {name}"), color),
            span.start,
            span.end
        );

        root = root.child(TreeNode::new(text));
    }

    root
}

fn append_steps(mut root: TreeNode, ctx: &ParseRenderCtx<'_>, steps: &[MatchedStep]) -> TreeNode {
    for step in steps {
        root = root.child(TreeNode::new(format_matched_step(
            ctx.file,
            step,
            &ctx.plan.tokens,
            ctx.color,
        )));
    }

    root
}

fn format_matched_step(file: &SourceFile, step: &MatchedStep, defs: &[rspot_core::TokenDef], color: bool) -> String {
    match step {
        MatchedStep::Token { token_id, span } => {
            let kind = defs
                .iter()
                .find(|def| def.id == *token_id)
                .map_or_else(|| "token".to_string(), |def| format_pattern(&def.pattern));

            let preview = escape_preview(span.slice(file.text()));

            format!(
                "{} {}..{} \"{preview}\"",
                Style::new().fg(Color::Cyan).paint(&kind, color),
                span.start,
                span.end
            )
        }
        MatchedStep::Skipped { token_count, span } => {
            let preview = escape_preview(span.slice(file.text()));
            let text = format!(
                "skip ({token_count} token(s)) {}..{} \"{preview}\"",
                span.start, span.end
            );

            Style::new().fg(Color::BrightBlack).paint(&text, color)
        }
    }
}
