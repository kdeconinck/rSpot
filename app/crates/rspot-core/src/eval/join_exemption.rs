// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Evaluation of `unless` clauses that exempt left facts from join rules.
use std::collections::{BTreeMap, HashSet};

use super::join::extract_key;
use super::{EvalError, FactInstance};
use crate::{EvalCtx, IgnoreRules, JoinExemption, JoinRule, Value, WhereExpr};

/// Exemptions of one join rule, with the key sets of `unless matching` clauses already collected.
pub(super) struct Exemptions<'a> {
    entries: Vec<Entry<'a>>,
}

enum Entry<'a> {
    Condition(&'a WhereExpr),
    Keys {
        on: &'a [String],
        keys: HashSet<Vec<String>>,
    },
}

impl<'a> Exemptions<'a> {
    /// Indexes the right-hand side of every `unless matching` clause of `rule`.
    pub(super) fn collect(
        rule: &'a JoinRule,
        facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
        errors: &mut Vec<EvalError>,
    ) -> Self {
        let entries = rule
            .exemptions
            .iter()
            .map(|exemption| match exemption {
                JoinExemption::Condition(expr) => Entry::Condition(expr),
                JoinExemption::Matching { source, fact, on } => {
                    let facts = facts_by_source.get(source).map_or(&[][..], Vec::as_slice);
                    let keys = facts
                        .iter()
                        .filter(|candidate| candidate.fact_name == *fact)
                        .filter_map(|candidate| extract_key(candidate, on, rule.id, errors))
                        .collect();

                    Entry::Keys { on, keys }
                }
            })
            .collect();

        Self { entries }
    }

    /// Returns whether any `unless` clause exempts `fact`.
    pub(super) fn exempts(&self, rule: &JoinRule, fact: &FactInstance, errors: &mut Vec<EvalError>) -> bool {
        self.entries.iter().any(|entry| match entry {
            Entry::Condition(expr) => condition_holds(expr, rule, fact, errors),
            Entry::Keys { on, keys } => extract_key(fact, on, rule.id, errors).is_some_and(|key| keys.contains(&key)),
        })
    }
}

fn condition_holds(expr: &WhereExpr, rule: &JoinRule, fact: &FactInstance, errors: &mut Vec<EvalError>) -> bool {
    let mut values: BTreeMap<String, Value> = fact.fields.clone();

    for meta in ["file.path", "file.dir", "file.name", "file.ext", "line", "span"] {
        if let Some(val) = fact.get(meta) {
            values.insert(meta.to_string(), val);
        }
    }

    let ctx = EvalCtx {
        captures: &BTreeMap::new(),
        values: Some(&values),
        source: "",
        ignore: IgnoreRules::default(),
        patterns: &[],
    };

    expr.try_matches_with(ctx).unwrap_or_else(|message| {
        errors.push(EvalError::for_rule(fact.file_path.clone(), fact.span, rule.id, message));
        false
    })
}
