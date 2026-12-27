// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Command-line entry point for rSpot.
use std::io::{self, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut stdout = io::stdout().lock();
    let mut stderr = io::stderr().lock();

    run(&args, &mut stdout, &mut stderr)
}

// Dispatches top-level CLI arguments and returns the process exit code.
fn run(args: &[String], stdout: &mut impl Write, stderr: &mut impl Write) -> ExitCode {
    match args {
        [] => {
            let _ = writeln!(stdout, "{}", format_help());

            ExitCode::SUCCESS
        }

        [flag] if flag == "--help" || flag == "-h" => {
            let _ = writeln!(stdout, "{}", format_help());

            ExitCode::SUCCESS
        }

        [other, ..] => {
            let _ = writeln!(stderr, "rspot: unknown argument '{other}'");

            ExitCode::FAILURE
        }
    }
}

fn format_help() -> String {
    format!("rspot {}\nUsage: rspot [--help]", rspot_core::version())
}

#[cfg(test)]
mod tests {
    use std::process::ExitCode;

    use super::run;

    fn run_cli(args: &[&str]) -> (ExitCode, String, String) {
        let owned: Vec<String> = args.iter().map(|arg| (*arg).to_string()).collect();
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let code = run(&owned, &mut stdout, &mut stderr);

        (
            code,
            String::from_utf8(stdout).unwrap(),
            String::from_utf8(stderr).unwrap(),
        )
    }

    #[test]
    fn run_no_arguments_returns_success() {
        // Arrange.
        let args: &[&str] = &[];

        // Act.
        let (code, _, _) = run_cli(args);

        // Assert.
        assert_eq!(code, ExitCode::SUCCESS);
    }

    #[test]
    fn run_no_arguments_prints_help_to_stdout() {
        // Arrange.
        let args: &[&str] = &[];

        // Act.
        let (_, stdout, _) = run_cli(args);

        // Assert.
        assert!(stdout.contains("Usage: rspot [--help]"));
    }

    #[test]
    fn run_no_arguments_leaves_stderr_empty() {
        // Arrange.
        let args: &[&str] = &[];

        // Act.
        let (_, _, stderr) = run_cli(args);

        // Assert.
        assert!(stderr.is_empty());
    }

    #[test]
    fn run_help_flag_returns_success() {
        // Arrange.
        let args = ["--help"];

        // Act.
        let (code, _, _) = run_cli(&args);

        // Assert.
        assert_eq!(code, ExitCode::SUCCESS);
    }

    #[test]
    fn run_help_flag_prints_help_to_stdout() {
        // Arrange.
        let args = ["--help"];

        // Act.
        let (_, stdout, _) = run_cli(&args);

        // Assert.
        assert!(stdout.contains("Usage: rspot [--help]"));
    }

    #[test]
    fn run_help_flag_leaves_stderr_empty() {
        // Arrange.
        let args = ["--help"];

        // Act.
        let (_, _, stderr) = run_cli(&args);

        // Assert.
        assert!(stderr.is_empty());
    }

    #[test]
    fn run_short_help_flag_returns_success() {
        // Arrange.
        let args = ["-h"];

        // Act.
        let (code, _, _) = run_cli(&args);

        // Assert.
        assert_eq!(code, ExitCode::SUCCESS);
    }

    #[test]
    fn run_short_help_flag_prints_help_to_stdout() {
        // Arrange.
        let args = ["-h"];

        // Act.
        let (_, stdout, _) = run_cli(&args);

        // Assert.
        assert!(stdout.contains("Usage: rspot [--help]"));
    }

    #[test]
    fn run_short_help_flag_leaves_stderr_empty() {
        // Arrange.
        let args = ["-h"];

        // Act.
        let (_, _, stderr) = run_cli(&args);

        // Assert.
        assert!(stderr.is_empty());
    }

    #[test]
    fn run_unknown_argument_returns_failure() {
        // Arrange.
        let args = ["bogus"];

        // Act.
        let (code, _, _) = run_cli(&args);

        // Assert.
        assert_eq!(code, ExitCode::FAILURE);
    }

    #[test]
    fn run_unknown_argument_reports_error_to_stderr() {
        // Arrange.
        let args = ["bogus"];

        // Act.
        let (_, _, stderr) = run_cli(&args);

        // Assert.
        assert!(stderr.contains("unknown argument 'bogus'"));
    }

    #[test]
    fn run_unknown_argument_leaves_stdout_empty() {
        // Arrange.
        let args = ["bogus"];

        // Act.
        let (_, stdout, _) = run_cli(&args);

        // Assert.
        assert!(stdout.is_empty());
    }
}
