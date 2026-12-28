// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Evaluates lowered plans and rules over target source token streams.
mod forbid;

pub use forbid::{evaluate_forbid, evaluate_source};
