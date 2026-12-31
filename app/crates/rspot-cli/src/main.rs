// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Command-line entry point for rSpot.
mod banner;
mod baseline;
mod cache;
mod commands;
mod definition;
mod files;
mod filter;
mod format;
mod machine_output;
#[cfg(test)]
mod output_tests;
mod playground_bundle;
mod snippet;

use std::io;
use std::process::ExitCode;

use commands::{AnalyzeCommand, InspectCommand, ParseCommand, PlanCommand, TestCommand, TokenizeCommand};
use rspot_ansi::AnsiMode;
use rspot_cmd::{CommandIo, Router, parse_args};
use rspot_output::IndentedWriter;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut stdout = io::stdout().lock();
    let mut stderr = io::stderr().lock();
    let no_color = args
        .iter()
        .take_while(|arg| *arg != "--")
        .any(|arg| arg == "--no-color" || arg == "-n");

    let color = AnsiMode::Auto.is_enabled() && !no_color;
    let mut io = CommandIo {
        stdout: &mut stdout,
        stderr: &mut stderr,
        color,
    };

    run(&args, &mut io)
}

fn run(args: &[String], io: &mut CommandIo<'_>) -> ExitCode {
    let color = io.color;
    let router = build_router();
    let is_analyze = args.first().is_some_and(|command| command == "analyze");
    let help_requested = args
        .iter()
        .take_while(|arg| *arg != "--")
        .any(|arg| arg == "--help" || arg == "-h");
    let machine_output = is_analyze
        && parse_args(&router.spec(), args)
            .is_ok_and(|parsed| matches!(parsed.option("format"), Some("json" | "sarif" | "html" | "github")));

    if !machine_output {
        let _ = writeln!(io.stdout, "{}\n", banner::format_banner(rspot_core::version(), color));
    }

    let stdout_indent = if color && !machine_output && !(is_analyze && !help_requested) {
        2
    } else {
        0
    };
    let stderr_indent = if color && !machine_output { 2 } else { 0 };
    let mut stdout = IndentedWriter::new(io.stdout, stdout_indent);
    let mut stderr = IndentedWriter::new(io.stderr, stderr_indent);
    let mut io = CommandIo {
        stdout: &mut stdout,
        stderr: &mut stderr,
        color,
    };

    router.dispatch(args, &mut io)
}

fn build_router() -> Router {
    Router::new("rspot", "Fast, declarative, multi-language static analysis.")
        .register(AnalyzeCommand)
        .register(TestCommand)
        .register(PlanCommand)
        .register(TokenizeCommand)
        .register(ParseCommand)
        .register(InspectCommand)
}
