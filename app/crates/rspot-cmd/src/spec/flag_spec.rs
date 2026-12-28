// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Flag and option specification for CLI commands.

/// Distinguishes boolean switches from flags that take a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FlagKind {
    /// Boolean flag that takes no value.
    Bool,

    /// Option flag that requires a following value.
    Value,
}

/// Describes a named long/short flag accepted by a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlagSpec {
    /// Long name without leading `--` (for example, `"no-color"`).
    pub long: &'static str,

    /// Optional single-character short flag without leading `-`.
    pub short: Option<char>,

    /// Short one-line description of the flag.
    pub summary: &'static str,

    /// Whether the flag is boolean or expects a value.
    pub kind: FlagKind,
}

impl FlagSpec {
    /// Creates a boolean flag specification.
    pub fn flag(long: &'static str, summary: &'static str) -> Self {
        Self {
            long,
            short: None,
            summary,
            kind: FlagKind::Bool,
        }
    }

    /// Creates a value-taking option specification.
    pub fn option(long: &'static str, summary: &'static str) -> Self {
        Self {
            long,
            short: None,
            summary,
            kind: FlagKind::Value,
        }
    }

    /// Attaches a single-character short alias to this flag.
    pub fn short(mut self, alias: char) -> Self {
        self.short = Some(alias);

        self
    }
}
