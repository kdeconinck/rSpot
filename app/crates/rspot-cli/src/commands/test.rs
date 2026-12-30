// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Handler for the `rspot test <def>` subcommand.
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use rspot_ansi::{Color, Style};
use rspot_cmd::{ArgSpec, Command, CommandIo, CommandSpec, FlagSpec, ParsedArgs};
use rspot_core::{CrossSourceRules, TestOutcome, TestResult, run_multi_tests_with_rules, run_tests_on_plans};
use rspot_output::Table;

use crate::definition::load_definition;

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
        let loaded = match load_definition(def_path) {
            Ok(loaded) => loaded,
            Err(message) => {
                io.write_error(&message);

                return ExitCode::FAILURE;
            }
        };

        let suite = loaded.suite;

        let mut results = run_tests_on_plans(&suite.plans, &loaded.ast.tests, &suite.interner);

        if !loaded.ast.multi_tests.is_empty() {
            let rules = CrossSourceRules {
                cross_plan: Some(&suite.cross_plan),
                derives: &suite.derives,
                joins: &suite.joins,
                groups: &suite.groups,
                queries: &suite.queries,
                require_any: &suite.require_any,
            };

            results.extend(run_multi_tests_with_rules(
                &suite.plans,
                rules,
                &loaded.ast.multi_tests,
                &suite.interner,
            ));
        }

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

struct TestCounts {
    passed: usize,
    failed: usize,
}

fn count_results(results: &[TestResult]) -> TestCounts {
    let passed = results.iter().filter(|result| result.is_passed()).count();
    let failed = results.len() - passed;

    TestCounts { passed, failed }
}

fn render_results(results: &[TestResult], counts: &TestCounts, elapsed: Duration, io: &mut CommandIo<'_>) {
    if !results.is_empty() {
        let _ = writeln!(io.stdout, "{}\n", build_result_table(results, io.color).render());
    }

    let summary = format!(
        "Tests: {} passed, {} failed - Finished in {:.3} seconds.",
        counts.passed,
        counts.failed,
        elapsed.as_secs_f64()
    );

    if io.color {
        let dim = Style::new().fg(Color::BrightBlack);
        let rule = dim.paint("────────────────────────────────────────────────────────────", true);
        let dot = dim.paint("·", true);
        let title = if counts.failed > 0 {
            format!(
                "{} {}",
                Style::new().bold().fg(Color::Red).paint("×", true),
                Style::new().bold().paint("Summary", true)
            )
        } else {
            format!(
                "{} {}",
                Style::new().bold().fg(Color::Green).paint("✓", true),
                Style::new().bold().fg(Color::Green).paint("Summary", true)
            )
        };
        let passed = Style::new().bold().fg(Color::Green).paint(&format!("{} passed", counts.passed), true);
        let failed = if counts.failed > 0 {
            Style::new().bold().fg(Color::Red).paint(&format!("{} failed", counts.failed), true)
        } else {
            dim.paint("0 failed", true)
        };
        let time = dim.paint(&format!("{:.3}s", elapsed.as_secs_f64()), true);

        let _ = writeln!(io.stdout, "{rule}\n{title}  {passed} {dot} {failed} {dot} {time}");
    } else {
        let _ = writeln!(io.stdout, "{summary}");
    }
}

fn build_result_table(results: &[TestResult], color: bool) -> Table {
    let mut table = Table::new().column_gap(1);
    let pass_style = Style::new().bold().fg(Color::Green);
    let fail_style = Style::new().bold().fg(Color::Red);
    let detail_style = Style::new().fg(Color::BrightBlack);

    for result in results {
        match &result.outcome {
            TestOutcome::Passed => {
                let badge = if color {
                    format!("  {}", pass_style.paint("✓", true))
                } else {
                    format!("{}:", pass_style.paint("[PASS]", false))
                };

                table.row([badge, result.name.clone()]);
            }
            TestOutcome::Failed(reason) => {
                if color {
                    let badge = format!("  {}", fail_style.paint("×", true));
                    let detail = detail_style.paint(&format!("╰─ {reason}"), true);

                    table.row([badge, Style::new().bold().paint(&result.name, true), detail]);
                } else {
                    let badge = format!("{}:", fail_style.paint("[FAIL]", false));
                    let detail = detail_style.paint(&format!("- {reason}"), false);

                    table.row([badge, result.name.clone(), detail]);
                }
            }
        }
    }

    table
}
