// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! JSON models retaining token, match, fact, plan, trace, diagnostic, and error details for browser tools.
mod debug;
mod inspect;
mod plan;
mod results;

use rspot_core::{JoinExemption, JoinRelation, MessageTemplate, Severity};

pub(crate) use debug::debug;
pub(crate) use inspect::{InspectAllReport, inspect_all};
pub(crate) use plan::{PlanReport, plan};
pub(crate) use results::{diagnostic, error, suppressed, test};

use crate::json::string;

pub(super) fn opt_string(text: Option<&str>) -> String {
    text.map_or_else(|| "null".into(), string)
}

pub(super) fn severity_label(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warn => "warn",
        Severity::Info => "info",
    }
}

pub(super) fn optional_template(template: Option<&MessageTemplate>) -> String {
    template.map_or_else(|| "null".into(), |item| string(&item.display_text()))
}

pub(super) fn relation_label(relation: JoinRelation) -> &'static str {
    match relation {
        JoinRelation::Matching => "matching",
        JoinRelation::Within => "within",
        JoinRelation::Before => "before",
        JoinRelation::After => "after",
        JoinRelation::SameLine => "same line as",
        JoinRelation::Adjacent => "adjacent to",
    }
}

pub(super) fn format_exemption(exemption: &JoinExemption) -> String {
    match exemption {
        JoinExemption::Condition(_) => "unless condition holds".to_string(),
        JoinExemption::Related {
            relation,
            source,
            fact,
            on,
        } => {
            let key = if on.is_empty() {
                String::new()
            } else {
                format!(" on ({})", on.join(", "))
            };
            format!("unless {} {source}.{fact}{key}", relation_label(*relation))
        }
    }
}
