// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Handler for the `rspot parse <def> <file>` subcommand.
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use rspot_ansi::{Color, Style};
use rspot_cmd::{ArgSpec, Command, CommandIo, CommandSpec, FlagSpec, ParsedArgs};
use rspot_core::{Interner, MatchedStep, ParseReport, RuleMatch, SourceFile, SourcePlan, SourceTable, parse_source};
use rspot_output::TreeNode;

use crate::definition::load_definition;
use crate::format::{escape_preview, format_pattern};

/// Prints matched rule pattern trees and skipped counts for a target file.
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

        let suite = loaded.suite;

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
            let report = match parse_source(plan, file) {
                Ok(report) => report,
                Err(errors) => {
                    for err in errors {
                        let pos = file.position(err.span.start);
                        let subject = err.display_subject(&suite.interner);
                        io.write_error(&format!(
                            "{}@{}:{}: {subject}: {}",
                            err.file_path, pos.line, pos.column, err.message
                        ));
                    }

                    return ExitCode::FAILURE;
                }
            };

            if show_header {
                if index > 0 {
                    let _ = writeln!(io.stdout);
                }

                let _ = writeln!(io.stdout, "Source {}:", suite.interner.resolve(plan.name));
            }

            render_report(file, &report, plan, &suite.interner, color, io);
        }

        ExitCode::SUCCESS
    }
}

fn render_report(
    file: &SourceFile,
    report: &ParseReport,
    plan: &SourcePlan,
    interner: &Interner,
    color: bool,
    io: &mut CommandIo<'_>,
) {
    let mut skipped_tokens = 0usize;

    for matched in &report.matches {
        skipped_tokens += count_skipped_tokens(matched);
        let tree = build_match_tree(file, matched, plan, interner, color);
        let _ = writeln!(io.stdout, "{}\n", tree.render());
    }

    let _ = writeln!(
        io.stdout,
        "Parsed {}: {} match(es), {} token(s) skipped, {} unknown span(s).",
        file.path(),
        report.matches.len(),
        skipped_tokens,
        report.stream.unknown_spans().len()
    );
}

fn count_skipped_tokens(matched: &RuleMatch) -> usize {
    matched
        .steps
        .iter()
        .map(|step| match step {
            MatchedStep::Skipped { token_count, .. } => *token_count,
            MatchedStep::Token { .. } => 0,
        })
        .sum()
}

fn build_match_tree(
    file: &SourceFile,
    matched: &RuleMatch,
    plan: &SourcePlan,
    interner: &Interner,
    color: bool,
) -> TreeNode {
    let header_style = Style::new().bold();
    let token_style = Style::new().fg(Color::Cyan);
    let skip_style = Style::new().fg(Color::BrightBlack);
    let pos = file.position(matched.span.start);
    let rule_name = interner.resolve(matched.rule_id);
    let label = format!(
        "{} ({}) {}@{}:{} [{}..{}]",
        header_style.paint(rule_name, color),
        matched.severity,
        file.path(),
        pos.line,
        pos.column,
        matched.span.start,
        matched.span.end
    );
    let mut root = TreeNode::new(label);
    let defs = &plan.tokens;

    for step in &matched.steps {
        let child_label = match step {
            MatchedStep::Token { token_id, span } => {
                let kind = defs
                    .iter()
                    .find(|def| def.id == *token_id)
                    .map_or_else(|| "token".to_string(), |def| format_pattern(&def.pattern));
                let preview = escape_preview(span.slice(file.text()));

                format!(
                    "{} {}..{} \"{}\"",
                    token_style.paint(&kind, color),
                    span.start,
                    span.end,
                    preview
                )
            }
            MatchedStep::Skipped { token_count, span } => {
                let preview = escape_preview(span.slice(file.text()));
                let text = format!(
                    "skip ({token_count} token(s)) {}..{} \"{preview}\"",
                    span.start, span.end
                );

                skip_style.paint(&text, color)
            }
        };

        root = root.child(TreeNode::new(child_label));
    }

    root
}
