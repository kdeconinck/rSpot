// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! End-to-end characterization tests for the public `rspot-core` inline test runner API.
use rspot_core::{
    CrossSourceRules, Interner, TestFailure, TestOutcome, lower_cross_fact_plan, lower_derived_rules,
    lower_group_rules, lower_join_rules, lower_query_rules, lower_require_any_rules, lower_source,
    parse_definition_file, run_multi_tests, run_multi_tests_with_rules, run_tests, run_tests_on_plans,
};

#[test]
fn test_failure_display_formats_all_variants() {
    // Arrange.
    let cases = [
        (
            TestFailure::UnknownSource {
                name: "cfg".to_string(),
            },
            "Unknown source 'cfg'.",
        ),
        (
            TestFailure::UnexpectedDiagnostics {
                actual: vec!["A@1".to_string(), "B@2".to_string()],
            },
            "Expected no diagnostics, got [A@1, B@2].",
        ),
        (
            TestFailure::MissingRule {
                rule_id: "R".to_string(),
                actual: Vec::new(),
            },
            "Expected 'R', got none.",
        ),
        (
            TestFailure::MissingRule {
                rule_id: "R".to_string(),
                actual: vec!["OTHER@1".to_string()],
            },
            "Expected 'R', got OTHER@1.",
        ),
        (
            TestFailure::UnexpectedLine {
                rule_id: "R".to_string(),
                actual_lines: vec![2, 5],
            },
            "Expected unlocated 'R', got line(s) [2, 5].",
        ),
        (
            TestFailure::ExtraRuleDiagnostics {
                rule_id: "R".to_string(),
                actual: vec!["R".to_string(), "X@1".to_string()],
            },
            "Expected only 'R', got [R, X@1].",
        ),
        (
            TestFailure::MissingDiagnostic {
                rule_id: "R".to_string(),
                expected_line: 3,
                actual: Vec::new(),
            },
            "Expected 'R' at line 3, got none.",
        ),
        (
            TestFailure::MissingDiagnostic {
                rule_id: "R".to_string(),
                expected_line: 3,
                actual: vec!["X@1".to_string()],
            },
            "Expected 'R' at line 3, got X@1.",
        ),
        (
            TestFailure::WrongLine {
                rule_id: "R".to_string(),
                expected_line: 3,
                actual_lines: vec![1, 4],
            },
            "Expected 'R' at line 3, got line(s) [1, 4].",
        ),
        (
            TestFailure::ExtraDiagnostics {
                rule_id: "R".to_string(),
                expected_line: 3,
                actual: vec!["R@3".to_string(), "X@4".to_string()],
            },
            "Expected only 'R' at line 3, got [R@3, X@4].",
        ),
        (
            TestFailure::EvaluationFailed {
                errors: vec!["e1".to_string(), "e2".to_string()],
            },
            "Evaluation error: e1; e2",
        ),
    ];

    // Act.
    let actual: Vec<String> = cases.iter().map(|(failure, _)| failure.to_string()).collect();

    // Assert.
    let expected: Vec<String> = cases.iter().map(|(_, msg)| (*msg).to_string()).collect();
    assert_eq!(actual, expected);
}

#[test]
fn run_tests_on_plans_unknown_source_returns_unknown_source_failure() {
    // Arrange.
    let definition = r#"
source txt from "*.txt" {
  warn A forbid "a" message "found"
}

test "Missing source" on other """
  a
""" expect none
"#;
    let parsed = parse_definition_file(definition).expect("definition should parse");
    let mut interner = Interner::new();
    let plan = lower_source(parsed.source.as_ref().expect("source"), &mut interner).expect("source should lower");

    // Act.
    let results = run_tests_on_plans(&[plan], &parsed.tests, &interner);

    // Assert.
    assert_eq!(
        results[0].outcome,
        TestOutcome::Failed(TestFailure::UnknownSource {
            name: "other".to_string(),
        })
    );
}

#[test]
fn run_tests_with_suppressed_diagnostic_passes_expect_none() {
    // Arrange.
    let definition = r#"
source txt from "*.txt" {
  ignore comments "//"
  warn A forbid "bad" message "found"
}

test "Suppressed" on txt """
  // spot:ignore A
  bad
""" expect none
"#;
    let parsed = parse_definition_file(definition).expect("definition should parse");
    let mut interner = Interner::new();
    let plan = lower_source(parsed.source.as_ref().expect("source"), &mut interner).expect("source should lower");

    // Act.
    let results = run_tests(&plan, &parsed.tests, &interner);

    // Assert.
    assert_eq!(results[0].outcome, TestOutcome::Passed);
}

#[test]
fn run_tests_with_rule_expectation_when_only_located_fires_reports_unexpected_line() {
    // Arrange.
    let definition = r#"
source txt from "*.txt" {
  warn A forbid "bad" message "found"
}

test "Located vs unlocated" on txt """
  bad
""" expect A
"#;
    let parsed = parse_definition_file(definition).expect("definition should parse");
    let mut interner = Interner::new();
    let plan = lower_source(parsed.source.as_ref().expect("source"), &mut interner).expect("source should lower");

    // Act.
    let results = run_tests(&plan, &parsed.tests, &interner);

    // Assert.
    assert_eq!(
        results[0].outcome,
        TestOutcome::Failed(TestFailure::UnexpectedLine {
            rule_id: "A".to_string(),
            actual_lines: vec![1],
        })
    );
}

#[test]
fn run_tests_with_wrong_line_reports_wrong_line_failure() {
    // Arrange.
    let definition = r#"
source txt from "*.txt" {
  warn A forbid "bad" message "found"
}

test "Wrong line" on txt """
  ok
  bad
""" expect A at 1
"#;
    let parsed = parse_definition_file(definition).expect("definition should parse");
    let mut interner = Interner::new();
    let plan = lower_source(parsed.source.as_ref().expect("source"), &mut interner).expect("source should lower");

    // Act.
    let results = run_tests(&plan, &parsed.tests, &interner);

    // Assert.
    assert_eq!(
        results[0].outcome,
        TestOutcome::Failed(TestFailure::WrongLine {
            rule_id: "A".to_string(),
            expected_line: 1,
            actual_lines: vec![2],
        })
    );
}

#[test]
fn run_multi_tests_with_rules_evaluates_cross_plan_derives_queries_and_require_any() {
    // Arrange.
    let definition = r#"
source svc from "*.svc" {
  fact Item match "item" name:ident
}

source cfg from "*.cfg" {
  fact Entry match "allow" name:ident
}

derive Flow.AllowedItem from svc.Item
  left join cfg.Entry as e on (name == name)

error MUST_ALLOW
  for each r in Flow.AllowedItem
  where !r.e.matched
  message "Item {r.name} missing."

error NEED_ENTRY
  require any cfg.Entry
  message "No cfg entries."

test "Missing allow" {
  file "a.svc" = """
    item orders
  """;
  file "a.cfg" = """
    allow users
  """;
  expect MUST_ALLOW at 1
}

test "Require any passes" {
  file "a.svc" = """
    item users
  """;
  file "a.cfg" = """
    allow users
  """;
  expect none
}

test "Require any fails" {
  file "a.svc" = """
    item users
  """;
  expect NEED_ENTRY
}
"#;
    let parsed = parse_definition_file(definition).expect("definition should parse");
    let mut interner = Interner::new();
    let plans: Vec<_> = parsed
        .all_sources()
        .map(|source| lower_source(source, &mut interner).expect("source should lower"))
        .collect();
    let derives =
        lower_derived_rules(&parsed.derive_rules, &plans, &interner).expect("derives should lower");
    let cross_plan = lower_cross_fact_plan(&plans, &derives, &interner).expect("cross plan should lower");
    let joins = lower_join_rules(&parsed.join_rules, &plans, &mut interner).expect("joins should lower");
    let groups = lower_group_rules(&parsed.group_rules, &plans, &mut interner).expect("groups should lower");
    let queries =
        lower_query_rules(&parsed.query_rules, &plans, &derives, &mut interner).expect("queries should lower");
    let require_any = lower_require_any_rules(&parsed.require_any_rules, &plans, &derives, &mut interner)
        .expect("require_any should lower");
    let rules = CrossSourceRules {
        cross_plan: Some(&cross_plan),
        derives: &derives,
        joins: &joins,
        groups: &groups,
        queries: &queries,
        require_any: &require_any,
    };

    // Act.
    let results = run_multi_tests_with_rules(&plans, rules, &parsed.multi_tests, &interner);

    // Assert.
    assert_eq!(
        results.iter().map(|r| &r.outcome).collect::<Vec<_>>(),
        vec![
            &TestOutcome::Passed,
            &TestOutcome::Passed,
            &TestOutcome::Failed(TestFailure::ExtraRuleDiagnostics {
                rule_id: "NEED_ENTRY".to_string(),
                actual: vec!["NEED_ENTRY".to_string(), "MUST_ALLOW@1".to_string()],
            }),
        ]
    );
}

#[test]
fn run_multi_tests_with_rules_evaluates_unique_and_deferred_fact_rule() {
    // Arrange.
    let definition = r#"
source svc from "*.svc" {
  fact Item match "item" name:ident {
    cfg_count = count(matching cfg.Cfg on (name))
  }
  error DUP_ITEM unique Item by (name) message "Duplicate {name}."
  error NEED_CFG for each i in Item where i.cfg_count == 0 message "Missing cfg for {i.name}."
}

source cfg from "*.cfg" {
  fact Cfg match "cfg" name:ident
}

test "Deferred and unique" {
  file "a.svc" = """
    item alpha
    item alpha
  """;
  file "b.cfg" = """
    cfg beta
  """;
  expect DUP_ITEM at 2
}
"#;
    let parsed = parse_definition_file(definition).expect("definition should parse");
    let mut interner = Interner::new();
    let plans: Vec<_> = parsed
        .all_sources()
        .map(|source| lower_source(source, &mut interner).expect("source should lower"))
        .collect();
    let cross_plan = lower_cross_fact_plan(&plans, &[], &interner).expect("cross plan should lower");
    let rules = CrossSourceRules {
        cross_plan: Some(&cross_plan),
        derives: &[],
        joins: &[],
        groups: &[],
        queries: &[],
        require_any: &[],
    };

    // Act.
    let results = run_multi_tests_with_rules(&plans, rules, &parsed.multi_tests, &interner);

    // Assert.
    assert_eq!(
        results[0].outcome,
        TestOutcome::Failed(TestFailure::ExtraDiagnostics {
            rule_id: "DUP_ITEM".to_string(),
            expected_line: 2,
            actual: vec![
                "NEED_CFG@1".to_string(),
                "DUP_ITEM@2".to_string(),
                "NEED_CFG@2".to_string(),
            ],
        })
    );
}

#[test]
fn run_multi_tests_with_no_cross_rules_skips_matching_unrelated_files() {
    // Arrange.
    let definition = r#"
source txt from "*.txt" {
  warn A forbid "bad" message "found"
}

test "Unrelated ignored" {
  file "notes.md" = """
    bad
  """;
  file "notes.txt" = """
    ok
  """;
  expect none
}
"#;
    let parsed = parse_definition_file(definition).expect("definition should parse");
    let mut interner = Interner::new();
    let plans: Vec<_> = parsed
        .all_sources()
        .map(|source| lower_source(source, &mut interner).expect("source should lower"))
        .collect();

    // Act.
    let results = run_multi_tests(&plans, &[], &[], &parsed.multi_tests, &interner);

    // Assert.
    assert_eq!(results[0].outcome, TestOutcome::Passed);
}
