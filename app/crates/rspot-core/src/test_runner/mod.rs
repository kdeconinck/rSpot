// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! In-memory runner for inline single-file `test` blocks.
mod failure;
mod result;
mod run;

pub use failure::TestFailure;
pub use result::{TestOutcome, TestResult};
pub use run::run_tests;
