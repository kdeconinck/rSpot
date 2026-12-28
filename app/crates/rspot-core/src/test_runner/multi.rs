// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Executes inline multi-file `test` blocks across one or more [`SourcePlan`]s and [`JoinRule`]s.
use std::collections::BTreeMap;

use super::run::check_expect;
use super::{TestOutcome, TestResult};
use crate::{
    FactInstance, Interner, JoinRule, MultiTestAst, SourcePlan, SourceTable, evaluate_joins, evaluate_source,
    evaluate_unique, extract_facts,
};

/// Executes each multi-file test in `tests` against all `plans` and `joins` in memory.
pub fn run_multi_tests(
    plans: &[SourcePlan],
    joins: &[JoinRule],
    tests: &[MultiTestAst],
    interner: &Interner,
) -> Vec<TestResult> {
    tests
        .iter()
        .map(|test| run_multi_single(plans, joins, test, interner))
        .collect()
}

fn run_multi_single(plans: &[SourcePlan], joins: &[JoinRule], test: &MultiTestAst, interner: &Interner) -> TestResult {
    let outcome = evaluate_multi_outcome(plans, joins, test, interner);

    TestResult {
        name: test.name.clone(),
        outcome,
    }
}

fn evaluate_multi_outcome(
    plans: &[SourcePlan],
    joins: &[JoinRule],
    test: &MultiTestAst,
    interner: &Interner,
) -> TestOutcome {
    let mut sources = SourceTable::new();
    let mut file_ids = Vec::with_capacity(test.files.len());

    for file in &test.files {
        file_ids.push(sources.add(file.path.as_str(), file.input.as_str()));
    }

    let mut diagnostics = Vec::new();
    let mut errors = Vec::new();
    let mut facts_by_source: BTreeMap<String, Vec<FactInstance>> = BTreeMap::new();

    for plan in plans {
        let source_name = interner.resolve(plan.name).to_string();
        let need_facts = !plan.unique_rules.is_empty() || !joins.is_empty();
        let mut plan_facts = Vec::new();

        for &source_id in &file_ids {
            let file = sources.get(source_id);

            if !plan.matches_path(file.path()) {
                continue;
            }

            match evaluate_source(plan, file) {
                Ok(found) => diagnostics.extend(found),
                Err(found) => errors.extend(found),
            }

            if need_facts {
                match extract_facts(plan, file) {
                    Ok(found) => plan_facts.extend(found),
                    Err(found) => errors.extend(found),
                }
            }
        }

        if !plan.unique_rules.is_empty() {
            match evaluate_unique(plan, &plan_facts) {
                Ok(found) => diagnostics.extend(found),
                Err(found) => errors.extend(found),
            }
        }

        facts_by_source.insert(source_name, plan_facts);
    }

    if !joins.is_empty() {
        match evaluate_joins(joins, &facts_by_source) {
            Ok(found) => diagnostics.extend(found),
            Err(found) => errors.extend(found),
        }
    }

    if !errors.is_empty() {
        let formatted = errors
            .iter()
            .map(|err| format!("{}: {}", err.display_subject(interner), err.message))
            .collect();

        return TestOutcome::Failed(super::TestFailure::EvaluationFailed { errors: formatted });
    }

    diagnostics.sort_by(|a, b| {
        sources
            .get(a.source)
            .path()
            .cmp(sources.get(b.source).path())
            .then_with(|| a.span.start.cmp(&b.span.start))
            .then_with(|| interner.resolve(a.rule_id).cmp(interner.resolve(b.rule_id)))
    });

    check_expect(&diagnostics, &sources, interner, &test.expect)
}

#[cfg(test)]
mod tests {
    use super::run_multi_tests;
    use crate::{Interner, TestFailure, TestOutcome, lower_join_rules, lower_source, parse_definition_file};

    fn run_multi(definition: &str) -> Vec<crate::TestResult> {
        let parsed = parse_definition_file(definition).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|source| lower_source(source, &mut interner).unwrap())
            .collect();
        let joins = lower_join_rules(&parsed.join_rules, &plans, &mut interner).unwrap();

        run_multi_tests(&plans, &joins, &parsed.multi_tests, &interner)
    }

    #[test]
    fn run_multi_tests_duplicate_unique_fact_across_files_passes_when_expected() {
        // Arrange.
        let def = r#"
source Api from "**/*.api" {
  fact Endpoint match verb:ident path:ident
  error DUP_ENDPOINT unique Endpoint by (verb, path) message "Duplicate {verb} {path}."
}

test "Detects duplicate route" {
  file "a.api" = """
    GET users
  """;
  file "b.api" = """
    GET users
  """;
  expect DUP_ENDPOINT at 1
}
"#;

        // Act.
        let results = run_multi(def);

        // Assert.
        assert_eq!(results[0].outcome, TestOutcome::Passed);
    }

    #[test]
    fn run_multi_tests_missing_companion_file_join_passes_when_expected() {
        // Arrange.
        let def = r#"
source AppSettings from "**/appsettings.json" {
  fact Settings match "{"
}

source DevAppSettings from "**/appsettings.Development.json" {
  fact DevSettings match "{"
}

warn MISSING_DEV
  require AppSettings.Settings matching DevAppSettings.DevSettings on (file.dir)
  message "Missing dev settings in '{file.dir}'."

test "Flags missing dev file" {
  file "svc-a/appsettings.json" = """
    {}
  """;
  file "svc-a/appsettings.Development.json" = """
    {}
  """;
  file "svc-b/appsettings.json" = """
    {}
  """;
  expect MISSING_DEV at 1
}
"#;

        // Act.
        let results = run_multi(def);

        // Assert.
        assert_eq!(results[0].outcome, TestOutcome::Passed);
    }

    #[test]
    fn run_multi_tests_matching_companion_files_expect_none_passes() {
        // Arrange.
        let def = r#"
source AppSettings from "**/appsettings.json" {
  fact Settings match "{"
}

source DevAppSettings from "**/appsettings.Development.json" {
  fact DevSettings match "{"
}

warn MISSING_DEV
  require AppSettings.Settings matching DevAppSettings.DevSettings on (file.dir)
  message "Missing dev settings."

test "Paired files pass" {
  file "svc-a/appsettings.json" = """
    {}
  """;
  file "svc-a/appsettings.Development.json" = """
    {}
  """;
  expect none
}
"#;

        // Act.
        let results = run_multi(def);

        // Assert.
        assert_eq!(results[0].outcome, TestOutcome::Passed);
    }

    #[test]
    fn run_multi_tests_unexpected_join_violation_reports_failure() {
        // Arrange.
        let def = r#"
source Api from "**/*.api" {
  fact Endpoint match verb:ident path:ident
}

source Blocked from "**/*.block" {
  fact Denied match verb:ident path:ident
}

error BLOCKED_ENDPOINT
  forbid Api.Endpoint matching Blocked.Denied on (verb, path)
  message "Blocked."

test "Expects clean workspace" {
  file "routes.api" = """
    GET admin
  """;
  file "deny.block" = """
    GET admin
  """;
  expect none
}
"#;

        // Act.
        let results = run_multi(def);

        // Assert.
        assert_eq!(
            results[0].outcome,
            TestOutcome::Failed(TestFailure::UnexpectedDiagnostics {
                actual: vec!["BLOCKED_ENDPOINT@1".to_string()],
            })
        );
    }
}
