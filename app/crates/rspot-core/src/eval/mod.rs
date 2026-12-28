// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Evaluates lowered plans and rules over target source token streams.
mod forbid;
mod match_step;
mod parse_report;
mod rule_match;

pub(crate) use forbid::match_from;
pub use forbid::{evaluate_forbid, evaluate_source, parse_source};
pub use match_step::MatchedStep;
pub use parse_report::ParseReport;
pub use rule_match::RuleMatch;
