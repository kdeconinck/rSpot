// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Handler for the `rspot test <def>` subcommand.
use std::fs;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use rspot_ansi::{Color, Style};
use rspot_cmd::{ArgSpec, Command, CommandIo, CommandSpec, FlagSpec, ParsedArgs};
use rspot_core::{
    DefinitionAst, Interner, SourcePlan, TestOutcome, TestResult, lower_source, parse_definition_file, run_tests,
};
use rspot_output::Table;

/// Runs inline `test` blocks declared in a `.rspot` definition file.
pub struct TestCommand;

impl Command for TestCommand {
    fn spec(&self) -> CommandSpec {
        CommandSpec::new("test", "Run inline tests declared in a definition file.")
            .arg(ArgSpec::required("def", "Path to the .rspot definition file."))
            .flag(FlagSpec::flag("no-color", "Disable ANSI color output.").short('n'))
    }

    fn run(&self, args: &ParsedArgs, io: &mut CommandIo<'_>) -> ExitCode {
        io.color = io.color && !args.has_flag("no-color");
        let def_path = Path::new(&args.positionals()[0]);
        let started = Instant::now();

        let mut interner = Interner::new();
        let loaded = match load_definition(def_path, &mut interner) {
            Ok(loaded) => loaded,
            Err(message) => {
                io.write_error(&message);

                return ExitCode::FAILURE;
            }
        };

        let results = run_tests(&loaded.plan, &loaded.ast.tests, &interner);
        let counts = count_results(&results);
        let elapsed = started.elapsed();

        render_results(&results, &counts, elapsed, io);

        if counts.failed > 0 {
            ExitCode::FAILURE
        } else {
            ExitCode::SUCCESS
        }
    }
}

struct LoadedDefinition {
    ast: DefinitionAst,
    plan: SourcePlan,
}

struct TestCounts {
    passed: usize,
    failed: usize,
}

fn load_definition(path: &Path, interner: &mut Interner) -> Result<LoadedDefinition, String> {
    let text = fs::read_to_string(path).map_err(|err| format!("Cannot read '{}': {err}.", path.display()))?;
    let ast = parse_definition_file(&text).map_err(|err| format!("{}: {err}.", path.display()))?;
    let plan = lower_source(&ast.source, interner).map_err(|err| format!("{}: {err}.", path.display()))?;

    Ok(LoadedDefinition { ast, plan })
}

fn count_results(results: &[TestResult]) -> TestCounts {
    let passed = results.iter().filter(|result| result.is_passed()).count();
    let failed = results.len() - passed;

    TestCounts { passed, failed }
}

fn render_results(results: &[TestResult], counts: &TestCounts, elapsed: Duration, io: &mut CommandIo<'_>) {
    if !results.is_empty() {
        let mut table = Table::new().column_gap(1);
        let pass_style = Style::new().bold().fg(Color::Green);
        let fail_style = Style::new().bold().fg(Color::Red);
        let detail_style = Style::new().fg(Color::BrightBlack);

        for result in results {
            match &result.outcome {
                TestOutcome::Passed => {
                    let badge = format!("{}:", pass_style.paint("[PASS]", io.color));
                    table.row([badge, result.name.clone()]);
                }
                TestOutcome::Failed(reason) => {
                    let badge = format!("{}:", fail_style.paint("[FAIL]", io.color));
                    let detail = detail_style.paint(&format!("- {reason}"), io.color);
                    table.row([badge, result.name.clone(), detail]);
                }
            }
        }

        let _ = writeln!(io.stdout, "{}\n", table.render());
    }

    let _ = writeln!(
        io.stdout,
        "Tests: {} passed, {} failed - Finished in {:.3} seconds.",
        counts.passed,
        counts.failed,
        elapsed.as_secs_f64()
    );
}
