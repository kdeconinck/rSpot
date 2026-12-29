// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowers top-level `require any <Source>.<Fact>` rules against compiled plans and derived facts.
use std::collections::BTreeSet;

use super::lower_derive::find_fact_fields;
use super::{DerivedRule, LowerError, MessageTemplate, RequireAnyRule, SourcePlan};
use crate::{Interner, RequireAnyRuleAst};

/// Lowers `require_any_asts`, verifying target facts exist and rejecting any fact-field placeholders.
pub fn lower_require_any_rules(
    require_any_asts: &[RequireAnyRuleAst],
    plans: &[SourcePlan],
    derived: &[DerivedRule],
    interner: &mut Interner,
) -> Result<Vec<RequireAnyRule>, LowerError> {
    let mut lowered = Vec::with_capacity(require_any_asts.len());
    let empty_allowed = BTreeSet::new();

    for rule in require_any_asts {
        let _ = find_fact_fields(plans, derived, interner, &rule.target)?;
        let message = MessageTemplate::compile(&rule.message.value, &empty_allowed, rule.message.span)?;
        let why = rule
            .why
            .as_ref()
            .map(|why_lit| MessageTemplate::compile(&why_lit.value, &empty_allowed, why_lit.span))
            .transpose()?;

        lowered.push(RequireAnyRule {
            id: interner.intern(&rule.id),
            severity: rule.severity,
            source: rule.target.source_name.clone(),
            fact: rule.target.fact_name.clone(),
            message,
            why,
            tags: rule.tags.clone(),
        });
    }

    Ok(lowered)
}
