// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Handler for the `rspot inspect <def> <file>` subcommand.
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use rspot_ansi::{Color, Style};
use rspot_cmd::{ArgSpec, Command, CommandIo, CommandSpec, FlagSpec, ParsedArgs};
use rspot_core::{FactDef, FactInstance, SourceFile, SourceTable, Value, extract_facts};
use rspot_output::TreeNode;

use crate::definition::load_definition;
use crate::format::escape_preview;

/// Dumps extracted facts, fields, computed values, and spans for a target file.
pub struct InspectCommand;

impl Command for InspectCommand {
    fn spec(&self) -> CommandSpec {
        CommandSpec::new("inspect", "Dump extracted facts, fields, and spans for a single file.")
            .arg(ArgSpec::required("def", "Path to the .rspot definition file."))
            .arg(ArgSpec::required("file", "Target file to inspect."))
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
            let facts = match extract_facts(plan, file) {
                Ok(facts) => facts,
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

            render_facts(file, &facts, &plan.facts, color, io);
        }

        ExitCode::SUCCESS
    }
}

fn render_facts(file: &SourceFile, facts: &[FactInstance], defs: &[FactDef], color: bool, io: &mut CommandIo<'_>) {
    for fact in facts {
        let tree = build_fact_tree(file, fact, defs, color);
        let _ = writeln!(io.stdout, "{}\n", tree.render());
    }

    let _ = writeln!(io.stdout, "Inspected {}: {} fact(s).", file.path(), facts.len());
}

fn build_fact_tree(file: &SourceFile, fact: &FactInstance, defs: &[FactDef], color: bool) -> TreeNode {
    let header_style = Style::new().bold();
    let key_style = Style::new().fg(Color::Cyan);
    let dim_style = Style::new().fg(Color::BrightBlack);
    let computed_names: HashSet<&str> = defs
        .iter()
        .find(|def| def.name == fact.fact_name)
        .map(|def| def.computed.iter().map(|field| field.name.as_str()).collect())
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
        let tag = if computed_names.contains(name.as_str()) {
            format!(" {}", dim_style.paint("(computed)", color))
        } else {
            String::new()
        };
        let child = format!("{}: {}{tag}", key_style.paint(name, color), format_value(value));
        root = root.child(TreeNode::new(child));
    }

    root
}

fn format_value(value: &Value) -> String {
    match value {
        Value::Str(text) => format!("\"{}\"", escape_preview(text)),
        Value::Int(num) => num.to_string(),
        Value::Bool(flag) => flag.to_string(),
    }
}
