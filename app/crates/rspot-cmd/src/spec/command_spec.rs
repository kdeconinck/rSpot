// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Command and subcommand specification tree.

use super::{ArgSpec, FlagSpec};

/// Describes a CLI command together with its arguments, flags, and subcommands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    /// Name of the command or subcommand.
    pub name: &'static str,

    /// Short one-line description of the command.
    pub summary: &'static str,

    /// Ordered positional argument specifications.
    pub args: Vec<ArgSpec>,

    /// Supported flags and options.
    pub flags: Vec<FlagSpec>,

    /// Nested subcommands.
    pub subcommands: Vec<CommandSpec>,
}

impl CommandSpec {
    /// Creates a new command specification with no arguments, flags, or subcommands.
    pub fn new(name: &'static str, summary: &'static str) -> Self {
        Self {
            name,
            summary,
            args: Vec::new(),
            flags: Vec::new(),
            subcommands: Vec::new(),
        }
    }

    /// Adds a positional argument specification.
    pub fn arg(mut self, arg: ArgSpec) -> Self {
        self.args.push(arg);

        self
    }

    /// Adds a flag or option specification.
    pub fn flag(mut self, flag: FlagSpec) -> Self {
        self.flags.push(flag);

        self
    }

    /// Adds a nested subcommand specification.
    pub fn subcommand(mut self, subcommand: CommandSpec) -> Self {
        self.subcommands.push(subcommand);

        self
    }

    /// Finds a direct subcommand by name.
    pub fn find_subcommand(&self, name: &str) -> Option<&CommandSpec> {
        self.subcommands.iter().find(|cmd| cmd.name == name)
    }

    /// Finds a flag specification by its long name.
    pub fn find_long_flag(&self, long: &str) -> Option<&FlagSpec> {
        self.flags.iter().find(|flag| flag.long == long)
    }

    /// Finds a flag specification by its short alias.
    pub fn find_short_flag(&self, short: char) -> Option<&FlagSpec> {
        self.flags.iter().find(|flag| flag.short == Some(short))
    }
}
