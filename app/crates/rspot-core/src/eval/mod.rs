// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Evaluates lowered plans and rules over target source token streams.
mod cross_fact;
mod cross_fact_cache;
mod derive;
mod error;
mod fact_instance;
mod facts;
mod fix;
mod forbid;
mod group;
mod inspect_trace;
mod join;
mod join_exemption;
mod match_step;
mod parse_report;
mod parse_trace;
mod require_any;
mod rule_match;
mod suppression;
mod unique;

pub(crate) use cross_fact::{
    eval_cross_fact_count, eval_cross_fact_exists, eval_cross_fact_lookup, eval_cross_fact_sum, eval_resolve,
};

pub use cross_fact::{evaluate_cross_plan, evaluate_cross_plan_with_liveness, evaluate_deferred_fact_rules};
pub(crate) use cross_fact_cache::CrossFactCache;
pub use derive::{evaluate_derives, evaluate_queries};
pub use error::EvalError;
pub use fact_instance::FactInstance;
pub use facts::extract_facts;
pub use fix::{
    EditPassResult, FixOptions, FixOutcome, FixStatus, apply_edits, apply_fixes_to_source, apply_fixes_to_source_with,
};

pub(crate) use forbid::{MatchCtx, MatchState, StartFilter, StreamCache, match_from};
pub use forbid::{SourceEval, evaluate_forbid, evaluate_source, evaluate_source_with_facts, parse_source};
pub use group::evaluate_groups;
pub use inspect_trace::{GroupTrace, JoinTrace, JoinTraceEntry, UniqueBucket, trace_groups, trace_joins, trace_unique};
pub use join::evaluate_joins;
pub use match_step::MatchedStep;
pub use parse_report::ParseReport;
pub use parse_trace::{ParseTrace, TracedFactMatch, TracedRuleMatch, parse_source_trace};
pub use require_any::evaluate_require_any;
pub use rule_match::RuleMatch;
pub(crate) use suppression::filter_file_suppressions;
pub use suppression::{
    SuppressedDiagnostic, Suppression, SuppressionTarget, collect_suppressions, filter_suppressed_diagnostics,
    filter_suppressed_diagnostics_detailed,
};

pub use unique::evaluate_unique;
