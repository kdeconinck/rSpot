// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Top-level command router handling `--help`, parsing errors, and subcommand dispatch.
use std::process::ExitCode;

use super::{Command, CommandIo};
use crate::{CommandSpec, FlagKind, format_help, format_usage, parse_args};

/// Registers CLI subcommands, renders help, and dispatches invocations to handlers.
pub struct Router {
    name: &'static str,
    summary: &'static str,
    commands: Vec<Box<dyn Command>>,
}

impl Router {
    /// Creates a new root router with the given program name and summary.
    pub fn new(name: &'static str, summary: &'static str) -> Self {
        Self {
            name,
            summary,
            commands: Vec::new(),
        }
    }

    /// Registers a subcommand handler on this router.
    pub fn register<C: Command + 'static>(mut self, command: C) -> Self {
        self.commands.push(Box::new(command));

        self
    }

    /// Builds the root [`CommandSpec`] including all registered subcommands.
    pub fn spec(&self) -> CommandSpec {
        let mut root = CommandSpec::new(self.name, self.summary);

        for command in &self.commands {
            root = root.subcommand(command.spec());
        }

        root
    }

    /// Parses `raw_args`, prints help or errors as needed, and runs the matched command.
    pub fn dispatch(&self, raw_args: &[String], io: &mut CommandIo<'_>) -> ExitCode {
        let root_spec = self.spec();

        if raw_args.is_empty() || is_help_flag(&raw_args[0]) {
            let _ = writeln!(io.stdout, "{}", format_help(&root_spec, &[self.name], io.color));

            return ExitCode::SUCCESS;
        }

        let Some(handler) = self.find_command(&raw_args[0]) else {
            let _ = writeln!(io.stderr, "{}\n", format_usage(&root_spec, &[self.name], io.color));
            io.write_error(&format!("Unknown command '{}'.", raw_args[0]));

            return ExitCode::FAILURE;
        };

        let sub_spec = handler.spec();
        let sub_args = &raw_args[1..];

        if requests_help(sub_args, &sub_spec) {
            let _ = writeln!(
                io.stdout,
                "{}",
                format_help(&sub_spec, &[self.name, sub_spec.name], io.color)
            );

            return ExitCode::SUCCESS;
        }

        let parsed = match parse_args(&root_spec, raw_args) {
            Ok(parsed) => parsed,
            Err(err) => {
                let _ = writeln!(
                    io.stderr,
                    "{}\n",
                    format_usage(&sub_spec, &[self.name, sub_spec.name], io.color)
                );
                io.write_error(&err.to_string());

                return ExitCode::FAILURE;
            }
        };

        handler.run(&parsed, io)
    }

    fn find_command(&self, name: &str) -> Option<&dyn Command> {
        self.commands
            .iter()
            .find(|cmd| cmd.spec().name == name)
            .map(Box::as_ref)
    }
}

fn is_help_flag(token: &str) -> bool {
    token == "--help" || token == "-h"
}

fn requests_help(args: &[String], spec: &CommandSpec) -> bool {
    let mut skip_next = false;

    for token in args {
        if skip_next {
            skip_next = false;

            continue;
        }

        if token == "--" {
            return false;
        }

        if is_help_flag(token) {
            return true;
        }

        skip_next = takes_separate_value(token, spec);
    }

    false
}

fn takes_separate_value(token: &str, spec: &CommandSpec) -> bool {
    if let Some(long) = token.strip_prefix("--") {
        return !long.contains('=')
            && spec
                .find_long_flag(long)
                .is_some_and(|flag| flag.kind == FlagKind::Value);
    }

    if let Some(short) = token.strip_prefix('-').filter(|value| value.chars().count() == 1) {
        let alias = short.chars().next().expect("char count checked as 1");

        return spec
            .find_short_flag(alias)
            .is_some_and(|flag| flag.kind == FlagKind::Value);
    }

    false
}

#[cfg(test)]
mod tests {
    use std::process::ExitCode;

    use super::{Command, CommandIo, Router};
    use crate::{ArgSpec, CommandSpec, FlagSpec, ParsedArgs};

    struct EchoCommand;

    impl Command for EchoCommand {
        fn spec(&self) -> CommandSpec {
            CommandSpec::new("echo", "Print input.")
                .arg(ArgSpec::required("text", "Text to print."))
                .flag(FlagSpec::option("label", "Prefix label.").short('l'))
        }

        fn run(&self, args: &ParsedArgs, io: &mut CommandIo<'_>) -> ExitCode {
            let text = &args.positionals()[0];

            if let Some(label) = args.option("label") {
                let _ = writeln!(io.stdout, "{label}: {text}");
            } else {
                let _ = writeln!(io.stdout, "{text}");
            }

            ExitCode::SUCCESS
        }
    }

    fn router() -> Router {
        Router::new("rspot", "Static analyzer.").register(EchoCommand)
    }

    fn run_router(args: &[&str]) -> (ExitCode, String, String) {
        let owned: Vec<String> = args.iter().map(|arg| (*arg).to_string()).collect();
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let code = {
            let mut io = CommandIo {
                stdout: &mut stdout,
                stderr: &mut stderr,
                color: false,
            };
            router().dispatch(&owned, &mut io)
        };

        (
            code,
            String::from_utf8(stdout).unwrap(),
            String::from_utf8(stderr).unwrap(),
        )
    }

    #[test]
    fn dispatch_no_args_returns_success() {
        // Arrange.
        let args: &[&str] = &[];

        // Act.
        let (code, _, _) = run_router(args);

        // Assert.
        assert_eq!(code, ExitCode::SUCCESS);
    }

    #[test]
    fn dispatch_no_args_prints_root_help() {
        // Arrange.
        let args: &[&str] = &[];

        // Act.
        let (_, stdout, _) = run_router(args);

        // Assert.
        assert!(stdout.contains("Usage: rspot <COMMAND>"));
    }

    #[test]
    fn dispatch_root_help_flag_prints_subcommand_list() {
        // Arrange.
        let args = ["--help"];

        // Act.
        let (_, stdout, _) = run_router(&args);

        // Assert.
        assert!(stdout.contains("echo  Print input."));
    }

    #[test]
    fn dispatch_subcommand_help_flag_prints_subcommand_usage_without_required_arg() {
        // Arrange.
        let args = ["echo", "--help"];

        // Act.
        let (_, stdout, _) = run_router(&args);

        // Assert.
        assert!(stdout.contains("Usage: rspot echo [OPTIONS] <text>"));
    }

    #[test]
    fn dispatch_help_flag_after_terminator_runs_command() {
        // Arrange.
        let args = ["echo", "--", "--help"];

        // Act.
        let (_, stdout, _) = run_router(&args);

        // Assert.
        assert_eq!(stdout, "--help\n");
    }

    #[test]
    fn dispatch_help_as_long_option_value_runs_command() {
        // Arrange.
        let args = ["echo", "--label", "--help", "hi"];

        // Act.
        let (_, stdout, _) = run_router(&args);

        // Assert.
        assert_eq!(stdout, "--help: hi\n");
    }

    #[test]
    fn dispatch_help_as_short_option_value_runs_command() {
        // Arrange.
        let args = ["echo", "-l", "--help", "hi"];

        // Act.
        let (_, stdout, _) = run_router(&args);

        // Assert.
        assert_eq!(stdout, "--help: hi\n");
    }

    #[test]
    fn dispatch_help_after_option_and_value_prints_subcommand_help() {
        // Arrange.
        let args = ["echo", "--label", "tag", "--help"];

        // Act.
        let (_, stdout, _) = run_router(&args);

        // Assert.
        assert!(stdout.contains("Usage: rspot echo [OPTIONS] <text>"));
    }

    #[test]
    fn dispatch_valid_subcommand_runs_handler_and_writes_output() {
        // Arrange.
        let args = ["echo", "hello"];

        // Act.
        let (_, stdout, _) = run_router(&args);

        // Assert.
        assert_eq!(stdout, "hello\n");
    }

    #[test]
    fn dispatch_unknown_command_returns_failure() {
        // Arrange.
        let args = ["bogus"];

        // Act.
        let (code, _, _) = run_router(&args);

        // Assert.
        assert_eq!(code, ExitCode::FAILURE);
    }

    #[test]
    fn dispatch_unknown_command_reports_error_to_stderr() {
        // Arrange.
        let args = ["bogus"];

        // Act.
        let (_, _, stderr) = run_router(&args);

        // Assert.
        assert_eq!(stderr, "Usage: rspot <COMMAND>\n\n[Error]: Unknown command 'bogus'.\n");
    }

    #[test]
    fn dispatch_parse_error_reports_error_to_stderr() {
        // Arrange.
        let args = ["echo"];

        // Act.
        let (_, _, stderr) = run_router(&args);

        // Assert.
        assert_eq!(
            stderr,
            "Usage: rspot echo [OPTIONS] <text>\n\n[Error]: Missing required argument '<text>'.\n"
        );
    }

    #[test]
    fn dispatch_parse_error_with_color_styles_error_badge_red() {
        // Arrange.
        let owned = vec!["echo".to_string()];
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();

        // Act.
        {
            let mut io = CommandIo {
                stdout: &mut stdout,
                stderr: &mut stderr,
                color: true,
            };
            let _ = router().dispatch(&owned, &mut io);
        }

        // Assert.
        let output = String::from_utf8(stderr).unwrap();
        assert!(output.ends_with("\n\n\x1b[1;31m[Error]\x1b[0m: Missing required argument '<text>'.\n"));
    }
}
