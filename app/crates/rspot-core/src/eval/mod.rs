// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Evaluates lowered plans and rules over target source token streams.
mod error;
mod fact_instance;
mod facts;
mod forbid;
mod join;
mod match_step;
mod parse_report;
mod rule_match;
mod unique;

pub use error::EvalError;
pub use fact_instance::FactInstance;
pub use facts::extract_facts;
pub(crate) use forbid::{MatchCtx, match_from, stream_for_steps};
pub use forbid::{evaluate_forbid, evaluate_source, parse_source};
pub use join::evaluate_joins;
pub use match_step::MatchedStep;
pub use parse_report::ParseReport;
pub use rule_match::RuleMatch;
pub use unique::evaluate_unique;
