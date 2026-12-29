// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Failure descriptions returned when an inline test expectation does not match.
use std::fmt;

/// Reason an inline `test` block failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TestFailure {
    /// Test targeted a source block name that does not exist.
    UnknownSource {
        /// Referenced source name.
        name: String,
    },

    /// Test expected no diagnostics, but at least one was reported.
    UnexpectedDiagnostics {
        /// Formatted `RULE@line` entries reported by the engine.
        actual: Vec<String>,
    },

    /// Test expected a repository-level rule without a line, but it did not fire.
    MissingRule {
        /// Expected rule identifier.
        rule_id: String,

        /// Formatted diagnostics that actually fired.
        actual: Vec<String>,
    },

    /// Test expected a repository-level rule without a line, but it fired at line(s).
    UnexpectedLine {
        /// Expected rule identifier.
        rule_id: String,

        /// Actual 1-based line numbers where `rule_id` fired.
        actual_lines: Vec<u32>,
    },

    /// Test expected only a repository-level rule, but additional diagnostics also fired.
    ExtraRuleDiagnostics {
        /// Expected rule identifier.
        rule_id: String,

        /// All formatted diagnostics reported by the engine.
        actual: Vec<String>,
    },

    /// Test expected a specific rule diagnostic, but it did not fire.
    MissingDiagnostic {
        /// Expected rule identifier.
        rule_id: String,

        /// Expected 1-based line number.
        expected_line: u32,

        /// Formatted `RULE@line` entries that actually fired.
        actual: Vec<String>,
    },

    /// Expected rule fired, but on a different line number.
    WrongLine {
        /// Expected rule identifier.
        rule_id: String,

        /// Expected 1-based line number.
        expected_line: u32,

        /// Actual 1-based line numbers where `rule_id` fired.
        actual_lines: Vec<u32>,
    },

    /// Expected rule fired at the expected line, but additional diagnostics were also reported.
    ExtraDiagnostics {
        /// Expected rule identifier.
        rule_id: String,

        /// Expected 1-based line number.
        expected_line: u32,

        /// All formatted `RULE@line` entries reported by the engine.
        actual: Vec<String>,
    },

    /// Evaluation failed due to a broken predicate, computed field, or key lookup.
    EvaluationFailed {
        /// Formatted runtime evaluation errors.
        errors: Vec<String>,
    },
}

impl fmt::Display for TestFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownSource { name } => write!(formatter, "Unknown source '{name}'."),
            Self::UnexpectedDiagnostics { actual } => {
                write!(formatter, "Expected no diagnostics, got [{}].", actual.join(", "))
            }
            Self::MissingRule { rule_id, actual } => {
                let got = if actual.is_empty() {
                    "none".to_string()
                } else {
                    actual.join(", ")
                };

                write!(formatter, "Expected '{rule_id}', got {got}.")
            }
            Self::UnexpectedLine { rule_id, actual_lines } => {
                let lines = actual_lines
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<String>>()
                    .join(", ");

                write!(formatter, "Expected unlocated '{rule_id}', got line(s) [{lines}].")
            }
            Self::ExtraRuleDiagnostics { rule_id, actual } => {
                write!(formatter, "Expected only '{rule_id}', got [{}].", actual.join(", "))
            }
            Self::MissingDiagnostic {
                rule_id,
                expected_line,
                actual,
            } => {
                let got = if actual.is_empty() {
                    "none".to_string()
                } else {
                    actual.join(", ")
                };

                write!(formatter, "Expected '{rule_id}' at line {expected_line}, got {got}.")
            }
            Self::WrongLine {
                rule_id,
                expected_line,
                actual_lines,
            } => {
                let lines = actual_lines
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<String>>()
                    .join(", ");

                write!(
                    formatter,
                    "Expected '{rule_id}' at line {expected_line}, got line(s) [{lines}]."
                )
            }
            Self::ExtraDiagnostics {
                rule_id,
                expected_line,
                actual,
            } => {
                write!(
                    formatter,
                    "Expected only '{rule_id}' at line {expected_line}, got [{}].",
                    actual.join(", ")
                )
            }
            Self::EvaluationFailed { errors } => {
                write!(formatter, "Evaluation error: {}", errors.join("; "))
            }
        }
    }
}
