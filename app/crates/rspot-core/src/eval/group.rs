// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Evaluator for cross-file and cross-source `group ... by (...)` aggregation rules.
use std::collections::{BTreeMap, HashMap};

use super::cross_fact::parse_strict_int;
use super::join::META_FIELDS;
use super::{EvalError, FactInstance};
use crate::{Diagnostic, EvalCtx, GroupCountRef, GroupRule, IgnoreRules, Value};

/// Representative fact, member list, and count for one composite key group.
pub(super) struct FactGroup<'a> {
    pub(super) representative: &'a FactInstance,
    pub(super) members: Vec<&'a FactInstance>,
}

/// Evaluates all `group_rules` after every referenced source has finished extracting its facts.
pub fn evaluate_groups(
    group_rules: &[GroupRule],
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
) -> Result<Vec<Diagnostic>, Vec<EvalError>> {
    let mut diagnostics = Vec::new();
    let mut errors = Vec::new();

    for rule in group_rules {
        evaluate_group_rule(rule, facts_by_source, &mut diagnostics, &mut errors);
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(diagnostics)
}

fn evaluate_group_rule(
    rule: &GroupRule,
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
    diagnostics: &mut Vec<Diagnostic>,
    errors: &mut Vec<EvalError>,
) {
    let Some(target_all) = facts_by_source.get(&rule.target_source) else {
        return;
    };

    let mut target_facts: Vec<&FactInstance> = target_all
        .iter()
        .filter(|fact| fact.fact_name == rule.target_fact)
        .collect();
    target_facts.sort_by(|a, b| {
        a.file_path
            .cmp(&b.file_path)
            .then_with(|| a.span.start.cmp(&b.span.start))
    });

    let groups = build_groups(rule, &target_facts, errors);
    let secondary_counts = collect_secondary_counts(rule, facts_by_source, errors);
    let empty_caps = BTreeMap::new();

    for (key, group) in groups {
        let Some(group_sums) = compute_group_sums(rule, &group.members, errors) else {
            continue;
        };
        let metrics = GroupMetrics {
            left_count: group.members.len() as i64,
            key: &key,
            secondary_counts: &secondary_counts,
            group_sums: &group_sums,
        };
        let values = build_group_values(rule, group.representative, &metrics);
        if group_filter_matches(rule, group.representative, &values, &empty_caps, errors) {
            diagnostics.push(build_group_diagnostic(rule, group.representative, &values));
        }
    }
}

fn group_filter_matches(
    rule: &GroupRule,
    representative: &FactInstance,
    values: &BTreeMap<String, Value>,
    empty_caps: &BTreeMap<String, crate::Span>,
    errors: &mut Vec<EvalError>,
) -> bool {
    let ctx = EvalCtx {
        captures: empty_caps,
        values: Some(values),
        source: "",
        ignore: IgnoreRules::default(),
        patterns: &[],
        cross_facts: None,
    };

    match rule.filter.try_matches_with(ctx) {
        Ok(passed) => passed,
        Err(message) => {
            errors.push(EvalError::for_rule(
                representative.file_path.to_string(),
                representative.span,
                rule.id,
                message,
            ));
            false
        }
    }
}

fn build_group_diagnostic(
    rule: &GroupRule,
    representative: &FactInstance,
    values: &BTreeMap<String, Value>,
) -> Diagnostic {
    Diagnostic {
        rule_id: rule.id,
        severity: rule.severity,
        location: Some(crate::DiagnosticLocation {
            source: representative.source_id,
            span: representative.span,
        }),
        message: rule.message.render_values(values),
        why: rule.why.as_ref().map(|tpl| tpl.render_values(values)),
    }
}

pub(super) fn build_groups<'a>(
    rule: &GroupRule,
    facts: &[&'a FactInstance],
    errors: &mut Vec<EvalError>,
) -> BTreeMap<Vec<String>, FactGroup<'a>> {
    let mut groups: BTreeMap<Vec<String>, FactGroup<'a>> = BTreeMap::new();

    for &fact in facts {
        let Some(key) = extract_key(fact, &rule.by, rule.id, errors) else {
            continue;
        };

        groups
            .entry(key)
            .and_modify(|group| group.members.push(fact))
            .or_insert(FactGroup {
                representative: fact,
                members: vec![fact],
            });
    }

    groups
}

pub(super) fn collect_secondary_counts(
    rule: &GroupRule,
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
    errors: &mut Vec<EvalError>,
) -> Vec<(String, HashMap<Vec<String>, i64>)> {
    rule.counts
        .iter()
        .map(|count_ref| {
            let counts = count_secondary_facts(count_ref, rule, facts_by_source, errors);
            (count_ref.key.clone(), counts)
        })
        .collect()
}

fn count_secondary_facts(
    count_ref: &GroupCountRef,
    rule: &GroupRule,
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
    errors: &mut Vec<EvalError>,
) -> HashMap<Vec<String>, i64> {
    let mut counts = HashMap::new();
    let Some(source_facts) = facts_by_source.get(&count_ref.source) else {
        return counts;
    };
    for fact in source_facts.iter().filter(|fact| fact.fact_name == count_ref.fact) {
        if let Some(key) = extract_key(fact, &rule.by, rule.id, errors) {
            *counts.entry(key).or_insert(0) += 1;
        }
    }
    counts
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
                format!("missing group key field '{field}' on fact '{}'", fact.fact_name),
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

pub(super) fn compute_group_sums(
    rule: &GroupRule,
    members: &[&FactInstance],
    errors: &mut Vec<EvalError>,
) -> Option<Vec<(String, i64)>> {
    let mut results = Vec::with_capacity(rule.sums.len());
    for sum_ref in &rule.sums {
        let total = sum_group_field(rule.id, &sum_ref.field, members, errors)?;
        results.push((sum_ref.key.clone(), total));
    }
    Some(results)
}

fn sum_group_field(
    rule_id: crate::Symbol,
    field: &str,
    members: &[&FactInstance],
    errors: &mut Vec<EvalError>,
) -> Option<i64> {
    let mut total: i64 = 0;
    for member in members {
        let num = read_group_member_int(rule_id, field, member, errors)?;
        total = match total.checked_add(num) {
            Some(next) => next,
            None => {
                errors.push(EvalError::for_rule(
                    member.file_path.to_string(),
                    member.span,
                    rule_id,
                    format!("integer overflow summing '{field}'"),
                ));
                return None;
            }
        };
    }
    Some(total)
}

fn read_group_member_int(
    rule_id: crate::Symbol,
    field: &str,
    member: &FactInstance,
    errors: &mut Vec<EvalError>,
) -> Option<i64> {
    let Some(val) = member.get(field) else {
        errors.push(EvalError::for_rule(
            member.file_path.to_string(),
            member.span,
            rule_id,
            format!("missing field '{field}' on fact '{}'", member.fact_name),
        ));
        return None;
    };
    match parse_strict_int(&val, field) {
        Ok(num) => Some(num),
        Err(message) => {
            errors.push(EvalError::for_rule(
                member.file_path.to_string(),
                member.span,
                rule_id,
                message,
            ));
            None
        }
    }
}

pub(super) struct GroupMetrics<'a> {
    pub(super) left_count: i64,
    pub(super) key: &'a [String],
    pub(super) secondary_counts: &'a [(String, HashMap<Vec<String>, i64>)],
    pub(super) group_sums: &'a [(String, i64)],
}

pub(super) fn build_group_values(
    rule: &GroupRule,
    representative: &FactInstance,
    metrics: &GroupMetrics<'_>,
) -> BTreeMap<String, Value> {
    let mut values = BTreeMap::new();

    for meta in META_FIELDS {
        if let Some(val) = representative.get(meta) {
            values.insert(meta.to_string(), val);
        }
    }

    for field in &rule.by {
        if let Some(val) = representative.get(field) {
            values.insert(field.clone(), val);
        }
    }

    values.insert("count()".to_string(), Value::Int(metrics.left_count));
    if !rule.by.iter().any(|field| field == "count") {
        values.insert("count".to_string(), Value::Int(metrics.left_count));
    }

    for (count_key, map) in metrics.secondary_counts {
        let total = map.get(metrics.key).copied().unwrap_or(0);
        values.insert(count_key.clone(), Value::Int(total));
    }

    for (sum_key, total) in metrics.group_sums {
        values.insert(sum_key.clone(), Value::Int(*total));
    }

    values
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::evaluate_groups;
    use crate::{Interner, SourceTable, extract_facts, lower_group_rules, lower_source, parse_definition_file};

    fn run_group_def(
        definition: &str,
        files_by_source: &[(&str, &[(&str, &str)])],
    ) -> (Vec<crate::Diagnostic>, SourceTable) {
        let parsed = parse_definition_file(definition).unwrap();
        let mut interner = Interner::new();
        let mut plans = Vec::new();
        let mut sources = SourceTable::new();
        let mut facts_by_source = BTreeMap::new();

        for source_ast in parsed.all_sources() {
            let plan = lower_source(source_ast, &mut interner).unwrap();
            let mut extracted = Vec::new();

            if let Some((_, files)) = files_by_source.iter().find(|(name, _)| *name == source_ast.name) {
                for &(path, text) in *files {
                    let id = sources.add(path, text);
                    extracted.extend(extract_facts(&plan, sources.get(id)).unwrap());
                }
            }

            facts_by_source.insert(source_ast.name.clone(), extracted);
            plans.push(plan);
        }

        let groups = lower_group_rules(&parsed.group_rules, &plans, &mut interner).unwrap();
        let diagnostics = evaluate_groups(&groups, &facts_by_source).unwrap();

        (diagnostics, sources)
    }

    #[test]
    fn evaluate_groups_flags_package_with_no_allow_once_across_files() {
        // Arrange.
        let def = r#"
source Policy from "**/*.policy" {
  fact Package match "package" name:ident
  fact Allow match "allow" "if" braces
}

warn PACKAGE_NO_ALLOW
  group Policy.Package by (file.dir)
  where count(Policy.Allow) == 0
  message "Package '{file.dir}' has no allow rule."
"#;
        let files = [(
            "Policy",
            [
                ("empty/a.policy", "package empty"),
                ("empty/b.policy", "package empty"),
                ("ok/c.policy", "package ok\nallow if { true }"),
            ]
            .as_slice(),
        )];

        // Act.
        let (diagnostics, sources) = run_group_def(def, &files);

        // Assert.
        assert_eq!(
            (
                diagnostics.len(),
                sources.get(diagnostics[0].location.unwrap().source).path(),
                diagnostics[0].message.as_str()
            ),
            (1, "empty/a.policy", "Package 'empty' has no allow rule.")
        );
    }

    #[test]
    fn evaluate_groups_counts_left_facts_in_group() {
        // Arrange.
        let def = r#"
source Policy from "**/*.policy" {
  fact Allow match "allow" "if" braces
}

warn TOO_MANY_ALLOWS
  group Policy.Allow by (file.dir)
  where count() > 2
  message "Directory '{file.dir}' has {count} allow rules."
"#;
        let files = [(
            "Policy",
            [
                ("auth/a.policy", "allow if { a }\nallow if { b }"),
                ("auth/b.policy", "allow if { c }"),
                ("billing/a.policy", "allow if { x }\nallow if { y }"),
            ]
            .as_slice(),
        )];

        // Act.
        let (diagnostics, sources) = run_group_def(def, &files);

        // Assert.
        assert_eq!(
            (
                diagnostics.len(),
                sources.get(diagnostics[0].location.unwrap().source).path(),
                diagnostics[0].message.as_str()
            ),
            (1, "auth/a.policy", "Directory 'auth' has 3 allow rules.")
        );
    }

    #[test]
    fn evaluate_groups_missing_secondary_source_yields_zero_count() {
        // Arrange.
        let def = r#"
source App from "**/app.txt" {
  fact Service match "service" name:ident
}

source Tests from "**/test.txt" {
  fact Suite match "suite" name:ident
}

warn MISSING_TEST
  group App.Service by (name)
  where count(Tests.Suite) == 0
  message "Service '{name}' has {count(Tests.Suite)} tests."
"#;
        let files = [("App", [("app.txt", "service auth")].as_slice())];

        // Act.
        let (diagnostics, _) = run_group_def(def, &files);

        // Assert.
        assert_eq!(
            (diagnostics.len(), diagnostics[0].message.as_str()),
            (1, "Service 'auth' has 0 tests.")
        );
    }

    #[test]
    fn evaluate_groups_combines_multiple_secondary_counts() {
        // Arrange.
        let def = r#"
source Policy from "**/*.policy" {
  fact Package match "package" name:ident
  fact Allow match "allow" name:ident
  fact Deny match "deny" name:ident
}

warn DENY_WITHOUT_ALLOW
  group Policy.Package by (name)
  where count(Policy.Allow) == 0 && count(Policy.Deny) > 0
  message "{name}: {count(Policy.Deny)} deny, {count(Policy.Allow)} allow"
"#;
        let files = [(
            "Policy",
            [
                ("a.policy", "package alpha\ndeny alpha\ndeny alpha"),
                ("b.policy", "package beta"),
                ("c.policy", "package gamma\nallow gamma\ndeny gamma"),
            ]
            .as_slice(),
        )];

        // Act.
        let (diagnostics, _) = run_group_def(def, &files);

        // Assert.
        assert_eq!(
            diagnostics.iter().map(|d| d.message.as_str()).collect::<Vec<_>>(),
            vec!["alpha: 2 deny, 0 allow"]
        );
    }

    #[test]
    fn evaluate_groups_unknown_group_key_returns_lower_error() {
        // Arrange.
        let def = r#"
source Policy from "**/*.policy" {
  fact Package match "package" name:ident
  fact Allow match "allow"
}

warn BAD_KEY
  group Policy.Package by (name)
  where count(Policy.Allow) == 0
  message "Missing."
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();

        // Act.
        let err = lower_group_rules(&parsed.group_rules, &plans, &mut interner).unwrap_err();

        // Assert.
        assert!(err.message.contains("unknown join key 'name' on 'Policy.Allow'"));
    }

    #[test]
    fn evaluate_groups_rejects_pattern_count_inside_group_where() {
        // Arrange.
        let def = r#"
source Policy from "**/*.policy" {
  fact Package match "package" name:ident
}

warn BAD_COUNT
  group Policy.Package by (name)
  where count(name, "a") > 0
  message "Bad."
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();

        // Act.
        let err = lower_group_rules(&parsed.group_rules, &plans, &mut interner).unwrap_err();

        // Assert.
        assert!(err.message.contains("cannot be used in a 'group' rule"));
    }

    #[test]
    fn evaluate_groups_sum_flags_invalid_total_and_interpolates_message() {
        // Arrange.
        let def = r#"
source Routing from "**/*.cfg" {
  fact Backend match "backend" pool:ident weight:int
}

error BAD_POOL_WEIGHT
  group Routing.Backend by (file.path, pool)
  where sum(weight) != 100
  message "Pool '{pool}' sums to {sum(weight)}, expected 100."
"#;
        let files = [(
            "Routing",
            [(
                "a.cfg",
                "backend api 60\nbackend api 40\nbackend web 70\nbackend web 20",
            )]
            .as_slice(),
        )];

        // Act.
        let (diagnostics, _) = run_group_def(def, &files);

        // Assert.
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].message, "Pool 'web' sums to 90, expected 100.");
    }

    #[test]
    fn evaluate_groups_sum_non_integer_reports_error_at_offending_fact() {
        // Arrange.
        let def = r#"
source Routing from "**/*.cfg" {
  fact Backend match "backend" pool:ident weight:ident
}

error BAD_POOL_WEIGHT
  group Routing.Backend by (pool)
  where sum(weight) != 100
  message "Bad."
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plan = lower_source(parsed.source.as_ref().unwrap(), &mut interner).unwrap();
        let mut sources = SourceTable::new();
        let a = sources.add("ok.cfg", "backend api 50");
        let b = sources.add("bad.cfg", "backend api abc");
        let mut facts = extract_facts(&plan, sources.get(a)).unwrap();
        facts.extend(extract_facts(&plan, sources.get(b)).unwrap());
        let groups = lower_group_rules(&parsed.group_rules, &[plan], &mut interner).unwrap();
        let facts_by_source = BTreeMap::from([("Routing".to_string(), facts)]);

        // Act.
        let errors = evaluate_groups(&groups, &facts_by_source).unwrap_err();

        // Assert.
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].file_path, "bad.cfg");
        assert!(errors[0].message.contains("must be an integer for sum"));
    }

    #[test]
    fn evaluate_groups_sum_overflow_reports_error_at_fact() {
        // Arrange.
        let def = r#"
source Routing from "**/*.cfg" {
  fact Backend match "backend" pool:ident weight:int
}

error BAD_POOL_WEIGHT
  group Routing.Backend by (pool)
  where sum(weight) != 0
  message "Bad."
"#;
        let files = [(
            "Routing",
            [("big.cfg", "backend api 9223372036854775807\nbackend api 1")].as_slice(),
        )];
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plan = lower_source(parsed.source.as_ref().unwrap(), &mut interner).unwrap();
        let mut sources = SourceTable::new();
        let mut facts = Vec::new();
        for &(path, text) in files[0].1 {
            let id = sources.add(path, text);
            facts.extend(extract_facts(&plan, sources.get(id)).unwrap());
        }
        let groups = lower_group_rules(&parsed.group_rules, &[plan], &mut interner).unwrap();
        let facts_by_source = BTreeMap::from([("Routing".to_string(), facts)]);

        // Act.
        let errors = evaluate_groups(&groups, &facts_by_source).unwrap_err();

        // Assert.
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].file_path, "big.cfg");
        assert!(errors[0].message.contains("integer overflow"));
    }

    #[test]
    fn evaluate_groups_sum_remains_usable_as_capture_name() {
        // Arrange.
        let def = r#"
source Routing from "**/*.cfg" {
  fact Backend match "backend" pool:ident sum:int
}

error BAD_SUM
  group Routing.Backend by (pool)
  where sum(sum) != 100
  message "Total {sum(sum)}."
"#;
        let files = [("Routing", [("a.cfg", "backend api 40\nbackend api 50")].as_slice())];

        // Act.
        let (diagnostics, _) = run_group_def(def, &files);

        // Assert.
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].message, "Total 90.");
    }
}
