// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Handler for the `rspot analyze <def> <dir>` subcommand.
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use rspot_ansi::{Color, Style};
use rspot_cmd::{ArgSpec, Command, CommandIo, CommandSpec, FlagSpec, ParsedArgs};
use rspot_core::{
    Diagnostic, FactInstance, Severity, SourceTable, evaluate_joins, evaluate_source, evaluate_unique, extract_facts,
};
use rspot_output::Table;

use crate::definition::{CompiledSuite, load_definition};
use crate::files::collect_files_matching;

/// Runs a `.rspot` definition against every matching file in a directory.
pub struct AnalyzeCommand;

impl Command for AnalyzeCommand {
    fn spec(&self) -> CommandSpec {
        CommandSpec::new("analyze", "Analyze files matching a definition in a directory.")
            .arg(ArgSpec::required("def", "Path to the .rspot definition file."))
            .arg(ArgSpec::required("dir", "Target directory to analyze."))
            .flag(FlagSpec::flag("no-color", "Disable ANSI color output.").short('n'))
    }

    fn run(&self, args: &ParsedArgs, io: &mut CommandIo<'_>) -> ExitCode {
        let color = io.color && !args.has_flag("no-color");
        io.color = color;
        let def_path = Path::new(&args.positionals()[0]);
        let target_dir = Path::new(&args.positionals()[1]);

        let started = Instant::now();
        let loaded = match load_definition(def_path) {
            Ok(loaded) => loaded,
            Err(message) => {
                io.write_error(&message);

                return ExitCode::FAILURE;
            }
        };

        let suite = match loaded.compile_suite(def_path) {
            Ok(suite) => suite,
            Err(message) => {
                io.write_error(&message);

                return ExitCode::FAILURE;
            }
        };

        let files = match load_sources(&suite, target_dir) {
            Ok(table) => table,
            Err(message) => {
                io.write_error(&message);

                return ExitCode::FAILURE;
            }
        };

        let diagnostics = run_suite(&suite, &files);
        let counts = count_severities(&diagnostics);
        let elapsed = started.elapsed();

        render_output(&diagnostics, &files, &counts, elapsed, color, io);

        if counts.errors > 0 {
            ExitCode::FAILURE
        } else {
            ExitCode::SUCCESS
        }
    }
}

struct SeverityCounts {
    errors: usize,
    warnings: usize,
    info: usize,
}

fn load_sources(suite: &CompiledSuite, root: &Path) -> Result<SourceTable, String> {
    let paths = collect_files_matching(root, |path| suite.plans.iter().any(|plan| plan.matches_path(path)))
        .map_err(|err| format!("Cannot scan '{}': {err}.", root.display()))?;

    let mut table = SourceTable::new();

    for path in paths {
        let relative = relative_display(root, &path);
        let content = fs::read_to_string(&path).map_err(|err| format!("Cannot read '{}': {err}.", path.display()))?;
        table.add(relative, content);
    }

    Ok(table)
}

fn relative_display(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn run_suite(suite: &CompiledSuite, sources: &SourceTable) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    let has_joins = !suite.joins.is_empty();
    let mut facts_by_source: BTreeMap<String, Vec<FactInstance>> = BTreeMap::new();

    for plan in &suite.plans {
        let need_facts = has_joins || !plan.unique_rules.is_empty();
        let mut plan_facts = Vec::new();

        for file in sources.iter() {
            if !plan.matches_path(file.path()) {
                continue;
            }

            diagnostics.extend(evaluate_source(plan, file));

            if need_facts {
                plan_facts.extend(extract_facts(plan, file));
            }
        }

        if !plan.unique_rules.is_empty() {
            diagnostics.extend(evaluate_unique(plan, &plan_facts));
        }

        if has_joins {
            let source_name = suite.interner.resolve(plan.name).to_string();
            facts_by_source.insert(source_name, plan_facts);
        }
    }

    if has_joins {
        diagnostics.extend(evaluate_joins(&suite.joins, &facts_by_source));
    }

    diagnostics.sort_by(|a, b| {
        sources
            .get(a.source)
            .path()
            .cmp(sources.get(b.source).path())
            .then_with(|| a.span.start.cmp(&b.span.start))
            .then_with(|| suite.interner.resolve(a.rule_id).cmp(suite.interner.resolve(b.rule_id)))
    });

    diagnostics
}

fn count_severities(diagnostics: &[Diagnostic]) -> SeverityCounts {
    let mut counts = SeverityCounts {
        errors: 0,
        warnings: 0,
        info: 0,
    };

    for diagnostic in diagnostics {
        match diagnostic.severity {
            Severity::Error => counts.errors += 1,
            Severity::Warn => counts.warnings += 1,
            Severity::Info => counts.info += 1,
        }
    }

    counts
}

fn render_output(
    diagnostics: &[Diagnostic],
    sources: &SourceTable,
    counts: &SeverityCounts,
    elapsed: Duration,
    color: bool,
    io: &mut CommandIo<'_>,
) {
    if !diagnostics.is_empty() {
        let mut table = Table::new().column_gap(1);

        for diagnostic in diagnostics {
            let file = sources.get(diagnostic.source);
            let pos = file.position(diagnostic.span.start);
            let badge = format!("[{}]", diagnostic.severity);
            let styled_badge = format!("{}:", severity_style(diagnostic.severity).paint(&badge, color));
            let location = format!("{}@{}:{}", file.path(), pos.line, pos.column);

            table.row([styled_badge, location, "-".to_string(), diagnostic.message.clone()]);
        }

        let _ = writeln!(io.stdout, "{}\n", table.render());
    }

    let _ = writeln!(
        io.stdout,
        "Analyzed {} file(s): {} error(s), {} warning(s), {} info - Analysis took {:.3} seconds.",
        sources.len(),
        counts.errors,
        counts.warnings,
        counts.info,
        elapsed.as_secs_f64()
    );
}

fn severity_style(severity: Severity) -> Style {
    match severity {
        Severity::Error => Style::new().bold().fg(Color::Red),
        Severity::Warn => Style::new().bold().fg(Color::Yellow),
        Severity::Info => Style::new().fg(Color::Cyan),
    }
}
