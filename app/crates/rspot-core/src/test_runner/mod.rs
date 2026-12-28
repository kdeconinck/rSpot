// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! In-memory runner for inline single-file and multi-file `test` blocks.
mod failure;
mod multi;
mod result;
mod run;

pub use failure::TestFailure;
pub use multi::{CrossSourceRules, run_multi_tests, run_multi_tests_with_rules};
pub use result::{TestOutcome, TestResult};
pub use run::{run_tests, run_tests_on_plans};
