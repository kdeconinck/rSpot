// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Trait implemented by each CLI subcommand handler.
use std::process::ExitCode;

use super::CommandIo;
use crate::{CommandSpec, ParsedArgs};

/// Represents a single runnable CLI command registered on a [`Router`](super::Router).
pub trait Command {
    /// Returns the declarative specification for this command.
    fn spec(&self) -> CommandSpec;

    /// Executes the command using parsed arguments and shared I/O streams.
    fn run(&self, args: &ParsedArgs, io: &mut CommandIo<'_>) -> ExitCode;
}
