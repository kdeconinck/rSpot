// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Executes inline `test` blocks in memory against a lowered [`SourcePlan`].
use super::{TestFailure, TestOutcome, TestResult};
use crate::eval::filter_file_suppressions;
use crate::{
    Diagnostic, FixOptions, FixStatus, IgnoreRules, Interner, SourcePlan, SourceTable, TestAst, TestExpectAst,
    apply_fixes_to_source, evaluate_source,
};

/// Executes each test in `tests` against `plan` using an in-memory [`SourceTable`].
pub fn run_tests(plan: &SourcePlan, tests: &[TestAst], interner: &Interner) -> Vec<TestResult> {
    tests.iter().map(|test| run_single(plan, test, interner)).collect()
}

/// Executes each single-file test against the matching [`SourcePlan`] in `plans`.
pub fn run_tests_on_plans(plans: &[SourcePlan], tests: &[TestAst], interner: &Interner) -> Vec<TestResult> {
    tests
        .iter()
        .map(|test| run_single_on_plans(plans, test, interner))
        .collect()
}

fn run_single_on_plans(plans: &[SourcePlan], test: &TestAst, interner: &Interner) -> TestResult {
    let Some(plan) = plans
        .iter()
        .find(|plan| interner.resolve(plan.name) == test.source_name)
    else {
        return TestResult {
            name: test.name.clone(),
            outcome: TestOutcome::Failed(TestFailure::UnknownSource {
                name: test.source_name.clone(),
            }),
        };
    };

    run_single(plan, test, interner)
}

fn run_single(plan: &SourcePlan, test: &TestAst, interner: &Interner) -> TestResult {
    let outcome = evaluate_outcome(plan, test, interner);

    TestResult {
        name: test.name.clone(),
        outcome,
    }
}

fn evaluate_outcome(plan: &SourcePlan, test: &TestAst, interner: &Interner) -> TestOutcome {
    let source_name = interner.resolve(plan.name);

    if test.source_name != source_name {
        return TestOutcome::Failed(TestFailure::UnknownSource {
            name: test.source_name.clone(),
        });
    }

    let mut sources = SourceTable::new();
    let id = sources.add("test_input", test.input.as_str());
    let mut diagnostics = match evaluate_source(plan, sources.get(id)) {
        Ok(diagnostics) => diagnostics,
        Err(errors) => {
            let formatted = errors
                .iter()
                .map(|err| format!("{}: {}", err.display_subject(interner), err.message))
                .collect();

            return TestOutcome::Failed(TestFailure::EvaluationFailed { errors: formatted });
        }
    };

    let ignore = IgnoreRules {
        comments: &plan.comments,
        comment_exceptions: &plan.comment_exceptions,
        strings: &plan.strings,
        interpolations: &plan.interpolations,
    };

    filter_file_suppressions(&mut diagnostics, sources.get(id), ignore, interner);

    let outcome = check_expect(&diagnostics, &sources, interner, &test.expect);

    if outcome != TestOutcome::Passed {
        return outcome;
    }

    let Some(expected) = &test.expected_fix else {
        return TestOutcome::Passed;
    };

    check_expected_fix(plan, test, &diagnostics, interner, expected)
}

fn check_expected_fix(
    plan: &SourcePlan,
    test: &TestAst,
    diagnostics: &[Diagnostic],
    interner: &Interner,
    expected: &str,
) -> TestOutcome {
    let rule_id = interner.resolve(diagnostics[0].rule_id).to_string();

    if diagnostics[0].fix.is_none() {
        return TestOutcome::Failed(TestFailure::MissingFix { rule_id });
    }

    let outcome = match apply_fixes_to_source(plan, "test_input", &test.input, interner, FixOptions::default()) {
        Ok(outcome) => outcome,
        Err(errors) => {
            let formatted = errors
                .iter()
                .map(|err| format!("{}: {}", err.display_subject(interner), err.message))
                .collect();

            return TestOutcome::Failed(TestFailure::EvaluationFailed { errors: formatted });
        }
    };

    match outcome.status {
        FixStatus::CycleDetected { .. } => {
            return TestOutcome::Failed(TestFailure::FixDidNotConverge {
                rule_id,
                status: "cycle detected".to_string(),
            });
        }
        FixStatus::MaxPassesReached { remaining } => {
            return TestOutcome::Failed(TestFailure::FixDidNotConverge {
                rule_id,
                status: format!("max passes reached ({remaining} edit(s) remaining)"),
            });
        }
        FixStatus::Converged => {}
    }

    if outcome.content == expected {
        return TestOutcome::Passed;
    }

    TestOutcome::Failed(TestFailure::FixMismatch {
        rule_id,
        expected: expected.to_string(),
        actual: outcome.content,
    })
}

pub(super) fn check_expect(
    diagnostics: &[Diagnostic],
    sources: &SourceTable,
    interner: &Interner,
    expect: &TestExpectAst,
) -> TestOutcome {
    let context = TestContext {
        diagnostics,
        sources,
        interner,
    };

    match expect {
        TestExpectAst::None => context.check_none(),
        TestExpectAst::Rule { rule_id, .. } => context.check_rule(rule_id),
        TestExpectAst::RuleAt { rule_id, line, .. } => context.check_rule_at(rule_id, *line),
    }
}

struct TestContext<'a> {
    diagnostics: &'a [Diagnostic],
    sources: &'a SourceTable,
    interner: &'a Interner,
}

impl TestContext<'_> {
    fn check_none(&self) -> TestOutcome {
        if self.diagnostics.is_empty() {
            return TestOutcome::Passed;
        }

        TestOutcome::Failed(TestFailure::UnexpectedDiagnostics {
            actual: self.format_actual(),
        })
    }

    fn check_rule(&self, expected_rule: &str) -> TestOutcome {
        let mut has_unlocated = false;
        let mut actual_lines = Vec::new();

        for diag in self
            .diagnostics
            .iter()
            .filter(|diag| self.interner.resolve(diag.rule_id) == expected_rule)
        {
            match diag.location {
                None => has_unlocated = true,
                Some(loc) => actual_lines.push(self.sources.get(loc.source).position(loc.span.start).line),
            }
        }

        if !has_unlocated && actual_lines.is_empty() {
            return TestOutcome::Failed(TestFailure::MissingRule {
                rule_id: expected_rule.to_string(),
                actual: self.format_actual(),
            });
        }

        if !has_unlocated {
            return TestOutcome::Failed(TestFailure::UnexpectedLine {
                rule_id: expected_rule.to_string(),
                actual_lines,
            });
        }

        if self.diagnostics.len() == 1 {
            return TestOutcome::Passed;
        }

        TestOutcome::Failed(TestFailure::ExtraRuleDiagnostics {
            rule_id: expected_rule.to_string(),
            actual: self.format_actual(),
        })
    }

    fn check_rule_at(&self, expected_rule: &str, expected_line: u32) -> TestOutcome {
        let actual_lines: Vec<u32> = self
            .diagnostics
            .iter()
            .filter(|diag| self.interner.resolve(diag.rule_id) == expected_rule)
            .filter_map(|diag| {
                diag.location
                    .map(|loc| self.sources.get(loc.source).position(loc.span.start).line)
            })
            .collect();

        if actual_lines.is_empty() {
            return TestOutcome::Failed(TestFailure::MissingDiagnostic {
                rule_id: expected_rule.to_string(),
                expected_line,
                actual: self.format_actual(),
            });
        }

        if !actual_lines.contains(&expected_line) {
            return TestOutcome::Failed(TestFailure::WrongLine {
                rule_id: expected_rule.to_string(),
                expected_line,
                actual_lines,
            });
        }

        // Exact-match contract: no extra occurrences or unrelated diagnostics are allowed.
        if self.diagnostics.len() == 1 {
            return TestOutcome::Passed;
        }

        TestOutcome::Failed(TestFailure::ExtraDiagnostics {
            rule_id: expected_rule.to_string(),
            expected_line,
            actual: self.format_actual(),
        })
    }

    fn format_actual(&self) -> Vec<String> {
        self.diagnostics
            .iter()
            .map(|diag| self.format_diagnostic_ref(diag))
            .collect()
    }

    fn format_diagnostic_ref(&self, diag: &Diagnostic) -> String {
        let rule = self.interner.resolve(diag.rule_id);
        let Some(loc) = diag.location else {
            return rule.to_string();
        };

        let line = self.sources.get(loc.source).position(loc.span.start).line;

        format!("{rule}@{line}")
    }
}

#[cfg(test)]
mod tests {
    use super::run_tests;
    use crate::{Interner, TestFailure, TestOutcome, lower_source, parse_definition_file};

    fn run_snippet(definition: &str) -> crate::TestResult {
        let parsed = parse_definition_file(definition).unwrap();
        let mut interner = Interner::new();
        let plan = lower_source(parsed.source.as_ref().unwrap(), &mut interner).unwrap();

        run_tests(&plan, &parsed.tests, &interner).pop().unwrap()
    }

    #[test]
    fn run_tests_matching_rule_and_line_passes() {
        // Arrange.
        let def = r#"
source txt from "*.txt" { warn NO_TODO forbid "TODO" message "m" }
test "Flags TODO" on txt """
  ok
  TODO
""" expect NO_TODO at 2
"#;

        // Act.
        let result = run_snippet(def);

        // Assert.
        assert_eq!(result.outcome, TestOutcome::Passed);
    }

    #[test]
    fn run_tests_expect_none_with_clean_input_passes() {
        // Arrange.
        let def = r#"
source txt from "*.txt" { warn NO_TODO forbid "TODO" message "m" }
test "Clean" on txt """
  all good
""" expect none
"#;

        // Act.
        let result = run_snippet(def);

        // Assert.
        assert!(result.is_passed());
    }

    #[test]
    fn run_tests_expect_none_with_diagnostic_reports_unexpected() {
        // Arrange.
        let def = r#"
source txt from "*.txt" { warn NO_TODO forbid "TODO" message "m" }
test "Clean" on txt """
  TODO
""" expect none
"#;

        // Act.
        let result = run_snippet(def);

        // Assert.
        assert_eq!(
            result.outcome,
            TestOutcome::Failed(TestFailure::UnexpectedDiagnostics {
                actual: vec!["NO_TODO@1".to_string()],
            })
        );
    }

    #[test]
    fn run_tests_missing_expected_rule_reports_missing() {
        // Arrange.
        let def = r#"
source txt from "*.txt" { warn NO_TODO forbid "TODO" message "m" }
test "Missing" on txt """
  all good
""" expect NO_TODO at 1
"#;

        // Act.
        let result = run_snippet(def);

        // Assert.
        assert_eq!(
            result.outcome,
            TestOutcome::Failed(TestFailure::MissingDiagnostic {
                rule_id: "NO_TODO".to_string(),
                expected_line: 1,
                actual: vec![],
            })
        );
    }

    #[test]
    fn run_tests_rule_on_different_line_reports_wrong_line() {
        // Arrange.
        let def = r#"
source txt from "*.txt" { warn NO_TODO forbid "TODO" message "m" }
test "Wrong line" on txt """
  ok
  TODO
""" expect NO_TODO at 1
"#;

        // Act.
        let result = run_snippet(def);

        // Assert.
        assert_eq!(
            result.outcome,
            TestOutcome::Failed(TestFailure::WrongLine {
                rule_id: "NO_TODO".to_string(),
                expected_line: 1,
                actual_lines: vec![2],
            })
        );
    }

    #[test]
    fn run_tests_extra_hit_of_same_rule_reports_extra_diagnostics() {
        // Arrange.
        let def = r#"
source txt from "*.txt" { warn NO_TODO forbid "TODO" message "m" }
test "Extra same rule" on txt """
  TODO
  TODO
""" expect NO_TODO at 1
"#;

        // Act.
        let result = run_snippet(def);

        // Assert.
        assert_eq!(
            result.outcome,
            TestOutcome::Failed(TestFailure::ExtraDiagnostics {
                rule_id: "NO_TODO".to_string(),
                expected_line: 1,
                actual: vec!["NO_TODO@1".to_string(), "NO_TODO@2".to_string()],
            })
        );
    }

    #[test]
    fn run_tests_unrelated_rule_alongside_expected_reports_extra_diagnostics() {
        // Arrange.
        let def = r#"
source txt from "*.txt" {
  warn FIRST  forbid "TODO"  message "m1"
  error SECOND forbid "FIXME" message "m2"
}
test "Extra other rule" on txt """
  TODO
  FIXME
""" expect FIRST at 1
"#;

        // Act.
        let result = run_snippet(def);

        // Assert.
        assert_eq!(
            result.outcome,
            TestOutcome::Failed(TestFailure::ExtraDiagnostics {
                rule_id: "FIRST".to_string(),
                expected_line: 1,
                actual: vec!["FIRST@1".to_string(), "SECOND@2".to_string()],
            })
        );
    }

    #[test]
    fn run_tests_unknown_source_name_reports_unknown_source() {
        // Arrange.
        let def = r#"
source txt from "*.txt" { warn NO_TODO forbid "TODO" message "m" }
test "Bad source" on other """
  TODO
""" expect NO_TODO at 1
"#;

        // Act.
        let result = run_snippet(def);

        // Assert.
        assert_eq!(
            result.outcome,
            TestOutcome::Failed(TestFailure::UnknownSource {
                name: "other".to_string(),
            })
        );
    }

    #[test]
    fn run_tests_evaluation_error_fails_expect_none_test() {
        // Arrange.
        let def = r#"
source cs from "*.cs" {
  warn BAD forbid "var" name:ident where name > 5 message "bad"
}
test "Looks clean without error propagation" on cs """
  var x
""" expect none
"#;

        // Act.
        let result = run_snippet(def);

        // Assert.
        assert!(matches!(
            result.outcome,
            TestOutcome::Failed(TestFailure::EvaluationFailed { .. })
        ));
    }

    #[test]
    fn run_tests_on_plans_matches_second_source_block() {
        // Arrange.
        let def = r#"
source A from "*.a" { warn RA forbid "aaa" message "a" }
source B from "*.b" { warn RB forbid "bbb" message "b" }
test "Matches second source" on B """
  bbb
""" expect RB at 1
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();

        // Act.
        let results = super::run_tests_on_plans(&plans, &parsed.tests, &interner);

        // Assert.
        assert_eq!(results[0].outcome, TestOutcome::Passed);
    }

    #[test]
    fn run_tests_inline_suppression_silences_expected_diagnostic() {
        // Arrange.
        let def = r#"
source cs from "*.cs" {
  ignore comments "//"
  warn NO_TODO forbid "TODO" message "m"
}
test "Suppressed TODO passes expect none" on cs """
  // spot:ignore NO_TODO -- tracked
  TODO
""" expect none
"#;

        // Act.
        let result = run_snippet(def);

        // Assert.
        assert_eq!(result.outcome, TestOutcome::Passed);
    }

    #[test]
    fn run_tests_matching_fix_output_passes() {
        // Arrange.
        let def = r#"
source api from "*.api" {
  info BLANK_LINE
    forbid "}" nl:newline not followed by newline kw:"rule"
    report kw
    message "Add a blank line before 'rule'."
    fix after nl "\n"
}
test "Adds blank line before rule" on api """
  rule A {}
  rule B {}
""" expect BLANK_LINE at 2 fix """
  rule A {}

  rule B {}
"""
"#;

        // Act.
        let result = run_snippet(def);

        // Assert.
        assert_eq!(result.outcome, TestOutcome::Passed);
    }

    #[test]
    fn run_tests_missing_fix_reports_missing_fix() {
        // Arrange.
        let def = r#"
source s from "*.s" {
  warn R forbid "a" message "m"
}
test "No fix" on s """
  a
""" expect R at 1 fix """
  b
"""
"#;

        // Act.
        let result = run_snippet(def);

        // Assert.
        assert_eq!(
            result.outcome,
            TestOutcome::Failed(TestFailure::MissingFix {
                rule_id: "R".to_string(),
            })
        );
    }

    #[test]
    fn run_tests_mismatched_fix_output_reports_fix_mismatch() {
        // Arrange.
        let def = r#"
source s from "*.s" {
  warn R forbid "a" message "m" fix "actual"
}
test "Mismatch" on s """
  a
""" expect R at 1 fix """
  expected
"""
"#;

        // Act.
        let result = run_snippet(def);

        // Assert.
        assert_eq!(
            result.outcome,
            TestOutcome::Failed(TestFailure::FixMismatch {
                rule_id: "R".to_string(),
                expected: "expected".to_string(),
                actual: "actual".to_string(),
            })
        );
    }

    #[test]
    fn run_tests_cyclic_fix_reports_did_not_converge() {
        // Arrange.
        let def = r#"
source s from "*.s" {
  warn A_TO_B forbid "a" message "m" fix "b"
  warn B_TO_A forbid "b" message "m" fix "a"
}
test "Cycle" on s """
  a
""" expect A_TO_B at 1 fix """
  b
"""
"#;

        // Act.
        let result = run_snippet(def);

        // Assert.
        assert_eq!(
            result.outcome,
            TestOutcome::Failed(TestFailure::FixDidNotConverge {
                rule_id: "A_TO_B".to_string(),
                status: "cycle detected".to_string(),
            })
        );
    }
}
