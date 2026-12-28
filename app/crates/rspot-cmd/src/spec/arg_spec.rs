// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Positional argument specification for CLI commands.

/// Describes a positional argument accepted by a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArgSpec {
    /// Display name used in help and error messages.
    pub name: &'static str,

    /// Short one-line description of the argument.
    pub summary: &'static str,

    /// Whether omitting this argument is a parse error.
    pub required: bool,
}

impl ArgSpec {
    /// Creates a required positional argument specification.
    pub fn required(name: &'static str, summary: &'static str) -> Self {
        Self {
            name,
            summary,
            required: true,
        }
    }

    /// Creates an optional positional argument specification.
    pub fn optional(name: &'static str, summary: &'static str) -> Self {
        Self {
            name,
            summary,
            required: false,
        }
    }
}
