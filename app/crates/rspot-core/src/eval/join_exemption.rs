// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Evaluation of `unless` clauses that exempt left facts from join rules.
use std::collections::BTreeMap;

use super::join::{META_FIELDS, RightFacts, insert_parent_values};
use super::{EvalError, FactInstance};
use crate::{EvalCtx, IgnoreRules, JoinExemption, JoinRelation, JoinRule, Value, WhereExpr};

/// Exemptions of one join rule, with the right-hand facts of `unless <relation>` clauses already indexed.
pub(super) struct Exemptions<'a> {
    entries: Vec<Entry<'a>>,
}

enum Entry<'a> {
    Condition(&'a WhereExpr),
    Related {
        relation: JoinRelation,
        on: &'a [String],
        same_kind: bool,
        right: RightFacts<'a>,
    },
}

impl<'a> Exemptions<'a> {
    /// Indexes the right-hand side of every `unless <relation>` clause of `rule`.
    pub(super) fn collect(
        rule: &'a JoinRule,
        facts_by_source: &'a BTreeMap<String, Vec<FactInstance>>,
        errors: &mut Vec<EvalError>,
    ) -> Self {
        let entries = rule
            .exemptions
            .iter()
            .map(|exemption| build_exemption_entry(exemption, rule, facts_by_source, errors))
            .collect();

        Self { entries }
    }

    /// Returns whether any `unless` clause exempts `fact`.
    pub(super) fn exempts(
        &self,
        rule: &JoinRule,
        fact: &FactInstance,
        parent: Option<&FactInstance>,
        errors: &mut Vec<EvalError>,
    ) -> bool {
        self.exempting_index(rule, fact, parent, errors).is_some()
    }

    /// Returns the index of the first `unless` clause that exempts `fact`, if any.
    pub(super) fn exempting_index(
        &self,
        rule: &JoinRule,
        fact: &FactInstance,
        parent: Option<&FactInstance>,
        errors: &mut Vec<EvalError>,
    ) -> Option<usize> {
        self.entries.iter().position(|entry| match entry {
            Entry::Condition(expr) => condition_holds(expr, rule, fact, parent, errors),
            Entry::Related {
                relation,
                on,
                same_kind,
                right,
            } => right
                .match_fact(*relation, on, rule.id, fact, *same_kind, errors)
                .is_some_and(|(matched, _)| matched),
        })
    }
}

fn build_exemption_entry<'a>(
    exemption: &'a JoinExemption,
    rule: &JoinRule,
    facts_by_source: &'a BTreeMap<String, Vec<FactInstance>>,
    errors: &mut Vec<EvalError>,
) -> Entry<'a> {
    let JoinExemption::Related {
        relation,
        source,
        fact,
        on,
    } = exemption
    else {
        let JoinExemption::Condition(expr) = exemption else {
            unreachable!("JoinExemption has only Condition and Related");
        };

        return Entry::Condition(expr);
    };

    let right_all = facts_by_source.get(source).map_or(&[][..], Vec::as_slice);
    let right = RightFacts::collect(*relation, fact, on, rule.id, right_all, errors);
    let same_kind = rule.left_source == *source && rule.left_fact == *fact;

    Entry::Related {
        relation: *relation,
        on,
        same_kind,
        right,
    }
}

fn condition_holds(
    expr: &WhereExpr,
    rule: &JoinRule,
    fact: &FactInstance,
    parent: Option<&FactInstance>,
    errors: &mut Vec<EvalError>,
) -> bool {
    let mut values: BTreeMap<String, Value> = fact.fields_map();

    for meta in META_FIELDS {
        if let Some(val) = fact.get(meta) {
            values.insert(meta.to_string(), val);
        }
    }

    if let Some(outer) = parent {
        insert_parent_values(&mut values, outer);
    }

    let ctx = EvalCtx {
        captures: &BTreeMap::new(),
        values: Some(&values),
        source: "",
        ignore: IgnoreRules::default(),
        patterns: &[],
        cross_facts: None,
    };

    expr.try_matches_with(ctx).unwrap_or_else(|message| {
        errors.push(EvalError::for_rule(
            fact.file_path.to_string(),
            fact.span,
            rule.id,
            message,
        ));

        false
    })
}
