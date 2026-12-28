// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Command-line entry point for rSpot.

mod commands;
mod files;

use std::io;
use std::process::ExitCode;

use commands::AnalyzeCommand;
use rspot_ansi::AnsiMode;
use rspot_cmd::{CommandIo, Router};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut stdout = io::stdout().lock();
    let mut stderr = io::stderr().lock();
    let color = AnsiMode::Auto.is_enabled();
    let mut io = CommandIo {
        stdout: &mut stdout,
        stderr: &mut stderr,
        color,
    };

    build_router().dispatch(&args, &mut io)
}

fn build_router() -> Router {
    Router::new("rspot", "Fast, declarative, multi-language static analysis.").register(AnalyzeCommand)
}
