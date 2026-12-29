// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Inspection traces for `unique`, `group ... by (...)`, and `require` / `forbid` join rules.
use std::collections::BTreeMap;

use super::group::{GroupMetrics, build_group_values, build_groups, collect_secondary_counts, compute_group_sums};
use super::join::RightFacts;
use super::join_exemption::Exemptions;
use super::{EvalError, FactInstance};
use crate::{EvalCtx, GroupRule, IgnoreRules, JoinKind, JoinRelation, JoinRule, SourcePlan, Symbol, Value};

/// One composite key bucket evaluated by a `unique` rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UniqueBucket {
    /// Interned identifier of the `unique` rule.
    pub rule_id: Symbol,

    /// Fact type checked for uniqueness.
    pub fact_name: String,

    /// Field names forming the composite key.
    pub key_fields: Vec<String>,

    /// Stringified key values for this bucket.
    pub key: Vec<String>,

    /// First occurrence kept as canonical.
    pub kept: FactInstance,

    /// Subsequent occurrences flagged as duplicates.
    pub duplicates: Vec<FactInstance>,
}

/// Evaluates `unique` rules across `facts` and returns every key bucket (kept first + duplicates).
pub fn trace_unique(plan: &SourcePlan, facts: &[FactInstance]) -> Result<Vec<UniqueBucket>, Vec<EvalError>> {
    if plan.unique_rules.is_empty() || facts.is_empty() {
        return Ok(Vec::new());
    }

    let mut buckets = Vec::new();
    let mut errors = Vec::new();

    for rule in &plan.unique_rules {
        trace_unique_rule(rule, facts, &mut buckets, &mut errors);
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(buckets)
}

fn trace_unique_rule(
    rule: &crate::UniqueRule,
    facts: &[FactInstance],
    buckets: &mut Vec<UniqueBucket>,
    errors: &mut Vec<EvalError>,
) {
    let mut candidates: Vec<&FactInstance> = facts
        .iter()
        .filter(|fact| fact.fact_name == rule.fact_name && !rule.is_excluded(&fact.file_path))
        .collect();

    sort_by_location(&mut candidates);

    let mut by_key: BTreeMap<Vec<String>, (FactInstance, Vec<FactInstance>)> = BTreeMap::new();

    for fact in candidates {
        let Some(key) = extract_trace_key(rule, fact, errors) else {
            continue;
        };

        by_key
            .entry(key)
            .and_modify(|(_, dups)| dups.push(fact.clone()))
            .or_insert_with(|| (fact.clone(), Vec::new()));
    }

    for (key, (kept, duplicates)) in by_key {
        buckets.push(UniqueBucket {
            rule_id: rule.id,
            fact_name: rule.fact_name.clone(),
            key_fields: rule.keys.clone(),
            key,
            kept,
            duplicates,
        });
    }
}

fn extract_trace_key(
    rule: &crate::UniqueRule,
    fact: &FactInstance,
    errors: &mut Vec<EvalError>,
) -> Option<Vec<String>> {
    let mut key = Vec::with_capacity(rule.keys.len());
    let mut missing = false;

    for field in &rule.keys {
        let Some(value) = fact.get(field) else {
            errors.push(EvalError::for_rule(
                fact.file_path.to_string(),
                fact.span,
                rule.id,
                format!("missing key field '{field}' on fact '{}'", fact.fact_name),
            ));

            missing = true;

            continue;
        };

        key.push(value_key(&value));
    }

    (!missing).then_some(key)
}

fn sort_by_location(facts: &mut [&FactInstance]) {
    facts.sort_by(|a, b| {
        a.file_path
            .cmp(&b.file_path)
            .then_with(|| a.span.start.cmp(&b.span.start))
    });
}

/// One composite key group evaluated by a `group ... by (...)` rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupTrace {
    /// Interned identifier of the `group` rule.
    pub rule_id: Symbol,

    /// Grouped target source name.
    pub target_source: String,

    /// Grouped target fact name.
    pub target_fact: String,

    /// Field names forming the group key.
    pub by: Vec<String>,

    /// Stringified key values for this group.
    pub key: Vec<String>,

    /// Number of target facts in this group (`count()`).
    pub count: i64,

    /// Counts from referenced `count(Source.Fact)` terms matching this group key.
    pub secondary_counts: Vec<(String, i64)>,

    /// First target fact representing this group.
    pub representative: FactInstance,

    /// Whether the group satisfied the rule's `where` condition (emitted a diagnostic).
    pub violated: bool,
}

/// Evaluates `group` rules across `facts_by_source` and returns a trace entry per formed group.
pub fn trace_groups(
    group_rules: &[GroupRule],
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
) -> Result<Vec<GroupTrace>, Vec<EvalError>> {
    let mut traces = Vec::new();
    let mut errors = Vec::new();

    for rule in group_rules {
        trace_group_rule(rule, facts_by_source, &mut traces, &mut errors);
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(traces)
}

fn trace_group_rule(
    rule: &GroupRule,
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
    traces: &mut Vec<GroupTrace>,
    errors: &mut Vec<EvalError>,
) {
    let Some(target_all) = facts_by_source.get(&rule.target_source) else {
        return;
    };

    let mut target_facts: Vec<&FactInstance> = target_all
        .iter()
        .filter(|fact| fact.fact_name == rule.target_fact)
        .collect();

    sort_by_location(&mut target_facts);

    let groups = build_groups(rule, &target_facts, errors);
    let secondary_counts = collect_secondary_counts(rule, facts_by_source, errors);
    let empty_caps = BTreeMap::new();

    for (key, group) in groups {
        if let Some(trace) = build_group_trace(rule, key, group, &secondary_counts, &empty_caps, errors) {
            traces.push(trace);
        }
    }
}

fn build_group_trace(
    rule: &GroupRule,
    key: Vec<String>,
    group: super::group::FactGroup<'_>,
    secondary_counts: &[(String, std::collections::HashMap<Vec<String>, i64>)],
    empty_caps: &BTreeMap<String, crate::Span>,
    errors: &mut Vec<EvalError>,
) -> Option<GroupTrace> {
    let group_sums = compute_group_sums(rule, &group.members, errors)?;
    let count = group.members.len() as i64;
    let metrics = GroupMetrics {
        left_count: count,
        key: &key,
        secondary_counts,
        group_sums: &group_sums,
    };

    let values = build_group_values(rule, group.representative, &metrics);
    let violated = eval_group_trace_filter(rule, group.representative, &values, empty_caps, errors)?;
    let sec = secondary_counts
        .iter()
        .map(|(name, map)| (name.clone(), map.get(&key).copied().unwrap_or(0)))
        .collect();

    Some(GroupTrace {
        rule_id: rule.id,
        target_source: rule.target_source.clone(),
        target_fact: rule.target_fact.clone(),
        by: rule.by.clone(),
        key,
        count,
        secondary_counts: sec,
        representative: group.representative.clone(),
        violated,
    })
}

fn eval_group_trace_filter(
    rule: &GroupRule,
    representative: &FactInstance,
    values: &BTreeMap<String, Value>,
    empty_caps: &BTreeMap<String, crate::Span>,
    errors: &mut Vec<EvalError>,
) -> Option<bool> {
    let ctx = EvalCtx {
        captures: empty_caps,
        values: Some(values),
        source: "",
        ignore: IgnoreRules::default(),
        patterns: &[],
        cross_facts: None,
    };

    match rule.filter.try_matches_with(ctx) {
        Ok(flag) => Some(flag),
        Err(message) => {
            errors.push(EvalError::for_rule(
                representative.file_path.to_string(),
                representative.span,
                rule.id,
                message,
            ));

            None
        }
    }
}

/// Evaluation outcome for a single left-hand fact inside a join rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinTraceEntry {
    /// Left-hand fact instance evaluated by the join rule.
    pub left: FactInstance,

    /// Whether a matching right-hand fact was found.
    pub matched: bool,

    /// Whether the join condition was violated before checking `unless` exemptions.
    pub violated: bool,

    /// Innermost enclosing parent fact for `forbid ... within`.
    pub parent: Option<FactInstance>,

    /// Zero-based index into `rule.exemptions` for the first matching `unless` clause, if exempted.
    pub exempted_by: Option<usize>,
}

/// Complete trace of one top-level `require` or `forbid` join rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinTrace {
    /// Interned identifier of the join rule.
    pub rule_id: Symbol,

    /// Join polarity (`Require` or `Forbid`).
    pub kind: JoinKind,

    /// Join relation (`Matching`, `Within`, `Before`, `After`, `SameLine`, `Adjacent`).
    pub relation: JoinRelation,

    /// Left-hand source name.
    pub left_source: String,

    /// Left-hand fact name.
    pub left_fact: String,

    /// Right-hand source name.
    pub right_source: String,

    /// Right-hand fact name.
    pub right_fact: String,

    /// Per-fact trace entries ordered by file path and byte offset.
    pub entries: Vec<JoinTraceEntry>,
}

/// Evaluates `join_rules` across `facts_by_source` and returns per-fact match and exemption traces.
pub fn trace_joins(
    join_rules: &[JoinRule],
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
) -> Result<Vec<JoinTrace>, Vec<EvalError>> {
    let mut traces = Vec::new();
    let mut errors = Vec::new();

    for rule in join_rules {
        if let Some(trace) = trace_join_rule(rule, facts_by_source, &mut errors) {
            traces.push(trace);
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(traces)
}

fn trace_join_rule(
    rule: &JoinRule,
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
    errors: &mut Vec<EvalError>,
) -> Option<JoinTrace> {
    let left_all = facts_by_source.get(&rule.left_source)?;
    let empty = Vec::new();
    let right_all = facts_by_source.get(&rule.right_source).unwrap_or(&empty);
    let right = RightFacts::collect(rule.relation, &rule.right_fact, &rule.on, rule.id, right_all, errors);
    let mut left_facts: Vec<&FactInstance> = left_all
        .iter()
        .filter(|fact| fact.fact_name == rule.left_fact)
        .collect();

    sort_by_location(&mut left_facts);

    let exemptions = Exemptions::collect(rule, facts_by_source, errors);
    let same_kind = rule.left_source == rule.right_source && rule.left_fact == rule.right_fact;
    let ctx = JoinTraceCtx {
        rule,
        right: &right,
        exemptions: &exemptions,
        same_kind,
    };

    let entries = left_facts
        .into_iter()
        .filter_map(|fact| trace_join_entry(&ctx, fact, errors))
        .collect();

    Some(JoinTrace {
        rule_id: rule.id,
        kind: rule.kind,
        relation: rule.relation,
        left_source: rule.left_source.clone(),
        left_fact: rule.left_fact.clone(),
        right_source: rule.right_source.clone(),
        right_fact: rule.right_fact.clone(),
        entries,
    })
}

struct JoinTraceCtx<'a> {
    rule: &'a JoinRule,
    right: &'a RightFacts<'a>,
    exemptions: &'a Exemptions<'a>,
    same_kind: bool,
}

fn trace_join_entry(
    ctx: &JoinTraceCtx<'_>,
    fact: &FactInstance,
    errors: &mut Vec<EvalError>,
) -> Option<JoinTraceEntry> {
    let rule = ctx.rule;
    let (matched, parent) = ctx
        .right
        .match_fact(rule.relation, &rule.on, rule.id, fact, ctx.same_kind, errors)?;

    let violated = match rule.kind {
        JoinKind::Require => !matched,
        JoinKind::Forbid => matched,
    };

    let exposed_parent = (rule.kind == JoinKind::Forbid && rule.relation == JoinRelation::Within)
        .then_some(parent)
        .flatten();

    let exempted_by = violated
        .then(|| ctx.exemptions.exempting_index(rule, fact, exposed_parent, errors))
        .flatten();

    Some(JoinTraceEntry {
        left: fact.clone(),
        matched,
        violated,
        parent: exposed_parent.cloned(),
        exempted_by,
    })
}

fn value_key(value: &Value) -> String {
    match value {
        Value::Str(text) | Value::IntText(text) => text.clone(),
        Value::Int(num) => num.to_string(),
        Value::Bool(flag) => flag.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{trace_groups, trace_joins, trace_unique};
    use crate::{
        Interner, SourceTable, extract_facts, lower_group_rules, lower_join_rules, lower_source, parse_definition_file,
    };

    #[test]
    fn trace_unique_groups_kept_first_and_duplicates() {
        // Arrange.
        let def = r#"
source s from "**/*.txt" {
  fact Item match name:ident
  error DUP unique Item by (name) message "dup {name}"
}
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plan = lower_source(parsed.source.as_ref().unwrap(), &mut interner).unwrap();
        let mut sources = SourceTable::new();
        let a = sources.add("a.txt", "alpha beta");
        let b = sources.add("b.txt", "alpha");
        let mut facts = extract_facts(&plan, sources.get(a)).unwrap();
        facts.extend(extract_facts(&plan, sources.get(b)).unwrap());

        // Act.
        let buckets = trace_unique(&plan, &facts).unwrap();

        // Assert.
        let alpha = buckets.iter().find(|b| b.key == vec!["alpha"]).unwrap();
        assert_eq!(&*alpha.kept.file_path, "a.txt");
        assert_eq!(alpha.duplicates.len(), 1);
    }

    #[test]
    fn trace_joins_and_groups_record_exemption_and_counts() {
        // Arrange.
        let def = r#"
source s from "**/*.txt" {
  fact Def match "def" name:ident
  fact Ref match "ref" name:ident
}
warn UNUSED require s.Def matching s.Ref on (name) unless name == "ignored" message "{name}"
warn TOO_MANY group s.Def by (file.path) where count() > 1 message "{count}"
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plan = lower_source(parsed.source.as_ref().unwrap(), &mut interner).unwrap();
        let joins = lower_join_rules(&parsed.join_rules, std::slice::from_ref(&plan), &mut interner).unwrap();
        let groups = lower_group_rules(&parsed.group_rules, std::slice::from_ref(&plan), &mut interner).unwrap();
        let mut sources = SourceTable::new();
        let a = sources.add("a.txt", "def ignored def used");
        let mut facts_by_source = BTreeMap::new();

        facts_by_source.insert("s".to_string(), extract_facts(&plan, sources.get(a)).unwrap());

        // Act.
        let join_traces = trace_joins(&joins, &facts_by_source).unwrap();
        let group_traces = trace_groups(&groups, &facts_by_source).unwrap();

        // Assert.
        assert_eq!(join_traces[0].entries[0].exempted_by, Some(0));
        assert!(join_traces[0].entries[1].violated);
        assert_eq!(group_traces[0].count, 2);
        assert!(group_traces[0].violated);
    }
}
