// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Structured pass/fail result types for inline `.rspot` tests.
use super::TestFailure;

/// Outcome of executing a single inline `test` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TestOutcome {
    /// Actual diagnostics matched the test expectation.
    Passed,

    /// Actual diagnostics differed from the test expectation.
    Failed(TestFailure),
}

/// Result record produced for a single inline `test` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestResult {
    /// Test name declared in the `.rspot` file.
    pub name: String,

    /// Pass/fail outcome.
    pub outcome: TestOutcome,
}

impl TestResult {
    /// Returns `true` if this test passed.
    pub fn is_passed(&self) -> bool {
        matches!(self.outcome, TestOutcome::Passed)
    }
}
