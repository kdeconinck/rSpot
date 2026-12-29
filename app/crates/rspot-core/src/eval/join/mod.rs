// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Cross-file and cross-source `require`/`forbid` join rule evaluation.
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap, HashSet};

use super::join_exemption::Exemptions;
use super::{EvalError, FactInstance};
use crate::{Diagnostic, JoinKind, JoinRelation, JoinRule, Value};

/// Implicit metadata keys exposed on every fact in join templates and `unless` conditions.
pub(super) const META_FIELDS: [&str; 9] = [
    "file.path",
    "file.dir",
    "file.name",
    "file.ext",
    "line",
    "end_line",
    "start",
    "end",
    "span",
];

/// Evaluates all `join_rules` after every referenced source has finished extracting its facts.
pub fn evaluate_joins(
    join_rules: &[JoinRule],
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
) -> Result<Vec<Diagnostic>, Vec<EvalError>> {
    let mut diagnostics = Vec::new();
    let mut errors = Vec::new();

    for rule in join_rules {
        evaluate_join_rule(rule, facts_by_source, &mut diagnostics, &mut errors);
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(diagnostics)
}

fn evaluate_join_rule(
    rule: &JoinRule,
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
    diagnostics: &mut Vec<Diagnostic>,
    errors: &mut Vec<EvalError>,
) {
    let Some(left_all) = facts_by_source.get(&rule.left_source) else {
        return;
    };

    let empty = Vec::new();
    let right_all = facts_by_source.get(&rule.right_source).unwrap_or(&empty);
    let left_facts = sorted_left_facts(left_all, &rule.left_fact);
    let exemptions = Exemptions::collect(rule, facts_by_source, errors);
    let ctx = JoinRuleCtx {
        rule,
        right_all,
        exemptions: &exemptions,
    };

    if rule.relation == JoinRelation::Matching {
        evaluate_matching_join(&ctx, left_facts, diagnostics, errors);
    } else {
        evaluate_positional_join(&ctx, left_facts, diagnostics, errors);
    }
}

struct JoinRuleCtx<'a> {
    rule: &'a JoinRule,
    right_all: &'a [FactInstance],
    exemptions: &'a Exemptions<'a>,
}

fn sorted_left_facts<'a>(left_all: &'a [FactInstance], fact_name: &str) -> Vec<&'a FactInstance> {
    let mut left_facts: Vec<&FactInstance> = left_all.iter().filter(|fact| fact.fact_name == fact_name).collect();

    left_facts.sort_by(|a, b| {
        a.file_path
            .cmp(&b.file_path)
            .then_with(|| a.span.start.cmp(&b.span.start))
    });

    left_facts
}

fn evaluate_matching_join(
    ctx: &JoinRuleCtx<'_>,
    left_facts: Vec<&FactInstance>,
    diagnostics: &mut Vec<Diagnostic>,
    errors: &mut Vec<EvalError>,
) {
    let rule = ctx.rule;
    let left_keys: Vec<Option<Vec<String>>> = left_facts
        .iter()
        .map(|fact| extract_key(fact, &rule.on, rule.id, errors))
        .collect();

    let needed: HashSet<&[String]> = left_keys.iter().filter_map(|key| key.as_deref()).collect();
    let matched_keys = collect_matching_right_keys(&rule.right_fact, &rule.on, rule.id, ctx.right_all, &needed, errors);

    for (fact, maybe_key) in left_facts.into_iter().zip(left_keys) {
        let Some(key) = maybe_key else {
            continue;
        };

        let matched = matched_keys.contains(&key);

        if is_join_violated(rule.kind, matched) && !ctx.exemptions.exempts(rule, fact, None, errors) {
            diagnostics.push(build_join_diagnostic(rule, fact, None));
        }
    }
}

fn evaluate_positional_join(
    ctx: &JoinRuleCtx<'_>,
    left_facts: Vec<&FactInstance>,
    diagnostics: &mut Vec<Diagnostic>,
    errors: &mut Vec<EvalError>,
) {
    let rule = ctx.rule;
    let same_kind = rule.left_source == rule.right_source && rule.left_fact == rule.right_fact;
    let right = RightFacts::collect(
        rule.relation,
        &rule.right_fact,
        &rule.on,
        rule.id,
        ctx.right_all,
        errors,
    );

    for fact in left_facts {
        let Some((matched, parent)) = right.match_fact(rule.relation, &rule.on, rule.id, fact, same_kind, errors)
        else {
            continue;
        };

        if !is_join_violated(rule.kind, matched) {
            continue;
        }

        let exposed_parent = (rule.kind == JoinKind::Forbid && rule.relation == JoinRelation::Within)
            .then_some(parent)
            .flatten();

        if !ctx.exemptions.exempts(rule, fact, exposed_parent, errors) {
            diagnostics.push(build_join_diagnostic(rule, fact, exposed_parent));
        }
    }
}

fn is_join_violated(kind: JoinKind, matched: bool) -> bool {
    match kind {
        JoinKind::Require => !matched,
        JoinKind::Forbid => matched,
    }
}

fn build_join_diagnostic(rule: &JoinRule, fact: &FactInstance, parent: Option<&FactInstance>) -> Diagnostic {
    let values = build_template_values(fact, parent);

    Diagnostic {
        rule_id: rule.id,
        severity: rule.severity,
        location: Some(crate::DiagnosticLocation {
            source: fact.source_id,
            span: fact.span,
        }),
        message: rule.message.render_values(&values),
        why: rule.why.as_ref().map(|tpl| tpl.render_values(&values)),
        fix: None,
    }
}

/// Right-hand facts indexed for the relation a join rule or exemption uses.
pub(super) enum RightFacts<'a> {
    /// Composite key tuples of every right fact (`matching ... on (...)`).
    Keys(HashSet<Vec<String>>),

    /// Right facts grouped by file path for positional relations.
    ByFile(HashMap<&'a str, Vec<&'a FactInstance>>),
}

impl<'a> RightFacts<'a> {
    pub(super) fn collect(
        relation: JoinRelation,
        right_fact: &str,
        on: &[String],
        rule_id: crate::Symbol,
        right_all: &'a [FactInstance],
        errors: &mut Vec<EvalError>,
    ) -> Self {
        let facts = right_all.iter().filter(|fact| fact.fact_name == right_fact);

        if relation != JoinRelation::Matching {
            let mut by_file: HashMap<&str, Vec<&FactInstance>> = HashMap::new();

            for fact in facts {
                by_file.entry(&*fact.file_path).or_default().push(fact);
            }

            return Self::ByFile(by_file);
        }

        Self::Keys(
            facts
                .filter_map(|fact| extract_key(fact, on, rule_id, errors))
                .collect(),
        )
    }

    /// Returns whether `fact` matches and (for `within`) its innermost enclosing right fact.
    pub(super) fn match_fact(
        &self,
        relation: JoinRelation,
        on: &[String],
        rule_id: crate::Symbol,
        fact: &FactInstance,
        same_kind: bool,
        errors: &mut Vec<EvalError>,
    ) -> Option<(bool, Option<&'a FactInstance>)> {
        match self {
            Self::Keys(keys) => extract_key(fact, on, rule_id, errors).map(|key| (keys.contains(&key), None)),
            Self::ByFile(by_file) => Some(match_fact_by_file(by_file, relation, fact, same_kind)),
        }
    }
}

fn match_fact_by_file<'a>(
    by_file: &HashMap<&'a str, Vec<&'a FactInstance>>,
    relation: JoinRelation,
    fact: &FactInstance,
    same_kind: bool,
) -> (bool, Option<&'a FactInstance>) {
    let candidates = by_file.get(&*fact.file_path).map_or(&[][..], Vec::as_slice);

    if relation == JoinRelation::Within {
        let parent = find_innermost_container(candidates, fact, same_kind);

        return (parent.is_some(), parent);
    }
    (matches_positional(relation, candidates, fact, same_kind), None)
}

/// Finds the innermost enclosing right fact in the same file; a fact never contains itself.
fn find_innermost_container<'a>(
    candidates: &[&'a FactInstance],
    fact: &FactInstance,
    same_kind: bool,
) -> Option<&'a FactInstance> {
    candidates
        .iter()
        .copied()
        .filter(|outer| {
            outer.span.start <= fact.span.start
                && fact.span.end <= outer.span.end
                && !(same_kind && outer.span == fact.span)
        })
        .min_by_key(|outer| (outer.span.end - outer.span.start, std::cmp::Reverse(outer.span.start)))
}

fn matches_positional(
    relation: JoinRelation,
    candidates: &[&FactInstance],
    fact: &FactInstance,
    same_kind: bool,
) -> bool {
    candidates.iter().any(|other| {
        if same_kind && other.span == fact.span {
            return false;
        }

        positional_pair_matches(relation, fact, other)
    })
}

fn positional_pair_matches(relation: JoinRelation, fact: &FactInstance, other: &FactInstance) -> bool {
    match relation {
        JoinRelation::Before => fact.span.end <= other.span.start,
        JoinRelation::After => other.span.end <= fact.span.start,
        JoinRelation::SameLine => fact.line <= other.end_line && other.line <= fact.end_line,
        JoinRelation::Adjacent => {
            fact.end_line.checked_add(1) == Some(other.line) || other.end_line.checked_add(1) == Some(fact.line)
        }
        JoinRelation::Matching | JoinRelation::Within => false,
    }
}

fn collect_matching_right_keys(
    right_fact: &str,
    on: &[String],
    rule_id: crate::Symbol,
    right_all: &[FactInstance],
    needed: &HashSet<&[String]>,
    errors: &mut Vec<EvalError>,
) -> HashSet<Vec<String>> {
    let facts = right_all.iter().filter(|fact| fact.fact_name == right_fact);

    if on.len() == 2 && !META_FIELDS.contains(&on[0].as_str()) && !META_FIELDS.contains(&on[1].as_str()) {
        return collect_pair_right_keys(facts, on, rule_id, needed, errors);
    }

    if on.len() == 1 && !META_FIELDS.contains(&on[0].as_str()) {
        return collect_single_right_keys(facts, on, rule_id, needed, errors);
    }

    let mut matched = HashSet::new();

    for fact in facts {
        if let Some(key) = extract_key(fact, on, rule_id, errors)
            && needed.contains(key.as_slice())
        {
            matched.insert(key);
        }
    }

    matched
}

fn collect_pair_right_keys<'a>(
    facts: impl Iterator<Item = &'a FactInstance>,
    on: &[String],
    rule_id: crate::Symbol,
    needed: &HashSet<&[String]>,
    errors: &mut Vec<EvalError>,
) -> HashSet<Vec<String>> {
    let mut matched = HashSet::new();
    let (f0, f1) = (on[0].as_str(), on[1].as_str());
    let needed_pairs: HashSet<(&str, &str)> = needed.iter().map(|key| (key[0].as_str(), key[1].as_str())).collect();

    for fact in facts {
        if let (Some(Value::Str(a) | Value::IntText(a)), Some(Value::Str(b) | Value::IntText(b))) =
            (fact.field(f0), fact.field(f1))
        {
            if needed_pairs.contains(&(a.as_str(), b.as_str())) {
                matched.insert(vec![a.clone(), b.clone()]);
            }

            continue;
        }

        if let Some(key) = extract_key(fact, on, rule_id, errors)
            && needed.contains(key.as_slice())
        {
            matched.insert(key);
        }
    }

    matched
}

fn collect_single_right_keys<'a>(
    facts: impl Iterator<Item = &'a FactInstance>,
    on: &[String],
    rule_id: crate::Symbol,
    needed: &HashSet<&[String]>,
    errors: &mut Vec<EvalError>,
) -> HashSet<Vec<String>> {
    let mut matched = HashSet::new();
    let f0 = on[0].as_str();
    let needed_single: HashSet<&str> = needed.iter().map(|key| key[0].as_str()).collect();

    for fact in facts {
        if let Some(Value::Str(a) | Value::IntText(a)) = fact.field(f0) {
            if needed_single.contains(a.as_str()) {
                matched.insert(vec![a.clone()]);
            }

            continue;
        }

        if let Some(key) = extract_key(fact, on, rule_id, errors)
            && needed.contains(key.as_slice())
        {
            matched.insert(key);
        }
    }

    matched
}

fn extract_key(
    fact: &FactInstance,
    fields: &[String],
    rule_id: crate::Symbol,
    errors: &mut Vec<EvalError>,
) -> Option<Vec<String>> {
    let mut key = Vec::with_capacity(fields.len());

    for field in fields {
        let Some(val) = fact.get(field) else {
            errors.push(EvalError::for_rule(
                fact.file_path.to_string(),
                fact.span,
                rule_id,
                format!("missing join key field '{field}' on fact '{}'", fact.fact_name),
            ));

            continue;
        };

        key.push(match val {
            Value::Str(text) | Value::IntText(text) => text,
            Value::Int(num) => num.to_string(),
            Value::Bool(flag) => flag.to_string(),
        });
    }

    (key.len() == fields.len()).then_some(key)
}

fn build_template_values(fact: &FactInstance, parent: Option<&FactInstance>) -> BTreeMap<String, Value> {
    let mut values: BTreeMap<String, Value> = fact.fields_map();

    for meta in META_FIELDS {
        if let Some(val) = fact.get(meta) {
            values.insert(meta.to_string(), val);
        }
    }

    if let Some(outer) = parent {
        insert_parent_values(&mut values, outer);
    }

    values
}

pub(super) fn insert_parent_values(values: &mut BTreeMap<String, Value>, parent: &FactInstance) {
    for meta in META_FIELDS {
        if let Some(val) = parent.get(meta) {
            values.insert(format!("parent.{meta}"), val);
        }
    }

    for (key, val) in &parent.fields {
        values.insert(format!("parent.{key}"), val.clone());
    }
}
