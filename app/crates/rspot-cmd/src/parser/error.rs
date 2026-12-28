// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Structured error values returned when CLI argument parsing fails.
use std::fmt;

/// Error produced while parsing command-line arguments against a [`CommandSpec`](crate::CommandSpec).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// Encountered a flag that is not declared on the selected command.
    UnknownFlag(String),

    /// A value-taking flag was given without a value.
    MissingValue(&'static str),

    /// A boolean flag was given an inline `=value`.
    UnexpectedFlagValue(&'static str),

    /// A required positional argument was omitted.
    MissingArg(&'static str),

    /// More positional arguments were passed than declared.
    UnexpectedArg(String),
}

impl fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFlag(flag) => write!(formatter, "Unknown flag '{flag}'."),
            Self::MissingValue(flag) => write!(formatter, "Flag '--{flag}' requires a value."),
            Self::UnexpectedFlagValue(flag) => write!(formatter, "Flag '--{flag}' does not take a value."),
            Self::MissingArg(arg) => write!(formatter, "Missing required argument '<{arg}>'."),
            Self::UnexpectedArg(arg) => write!(formatter, "Unexpected argument '{arg}'."),
        }
    }
}

impl std::error::Error for ParseError {}
