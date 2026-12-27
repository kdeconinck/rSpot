// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Diagnostic severity levels.
use std::fmt;

/// Severity level assigned to a rule diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// Informational finding that does not fail analysis.
    Info,

    /// Warning finding that does not fail analysis.
    Warn,

    /// Error finding that causes analysis to exit with a failure code.
    Error,
}

impl Severity {
    /// Returns the display label for this severity.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Info => "Info",
            Self::Warn => "Warn",
            Self::Error => "Error",
        }
    }
}

impl fmt::Display for Severity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::Severity;

    #[test]
    fn as_str_info_returns_label() {
        // Arrange.
        let severity = Severity::Info;

        // Act.
        let label = severity.as_str();

        // Assert.
        assert_eq!(label, "Info");
    }

    #[test]
    fn as_str_warn_returns_label() {
        // Arrange.
        let severity = Severity::Warn;

        // Act.
        let label = severity.as_str();

        // Assert.
        assert_eq!(label, "Warn");
    }

    #[test]
    fn as_str_error_returns_label() {
        // Arrange.
        let severity = Severity::Error;

        // Act.
        let label = severity.as_str();

        // Assert.
        assert_eq!(label, "Error");
    }

    #[test]
    fn display_error_writes_label() {
        // Arrange.
        let severity = Severity::Error;

        // Act.
        let text = severity.to_string();

        // Assert.
        assert_eq!(text, "Error");
    }
}
