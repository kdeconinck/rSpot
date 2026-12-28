// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Structured result produced by parsing CLI arguments.
use std::collections::HashMap;

/// Parsed command path, positional arguments, and flag values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedArgs {
    command_path: Vec<&'static str>,
    positionals: Vec<String>,
    bool_flags: Vec<&'static str>,
    value_flags: HashMap<&'static str, String>,
}

impl ParsedArgs {
    pub(crate) fn new(command_path: Vec<&'static str>) -> Self {
        Self {
            command_path,
            positionals: Vec::new(),
            bool_flags: Vec::new(),
            value_flags: HashMap::new(),
        }
    }

    pub(crate) fn push_positional(&mut self, value: String) {
        self.positionals.push(value);
    }

    pub(crate) fn set_flag(&mut self, name: &'static str) {
        if !self.bool_flags.contains(&name) {
            self.bool_flags.push(name);
        }
    }

    pub(crate) fn set_option(&mut self, name: &'static str, value: String) {
        self.value_flags.insert(name, value);
    }

    /// Returns the matched command path (for example, `["rspot", "analyze"]`).
    pub fn command_path(&self) -> &[&'static str] {
        &self.command_path
    }

    /// Returns the parsed positional arguments in order.
    pub fn positionals(&self) -> &[String] {
        &self.positionals
    }

    /// Returns `true` if the boolean flag `name` was supplied.
    pub fn has_flag(&self, name: &str) -> bool {
        self.bool_flags.contains(&name)
    }

    /// Returns the value supplied for option `name`, if present.
    pub fn option(&self, name: &str) -> Option<&str> {
        self.value_flags.get(name).map(String::as_str)
    }
}
