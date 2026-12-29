// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Evaluates top-level `require any <Source>.<Fact>` rules.
use std::collections::BTreeMap;

use super::FactInstance;
use crate::{Diagnostic, RequireAnyRule};

/// Emits one unlocated repository-level diagnostic for each rule whose target fact has zero instances.
pub fn evaluate_require_any(
    rules: &[RequireAnyRule],
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
) -> Vec<Diagnostic> {
    let empty = BTreeMap::new();
    let mut diagnostics = Vec::new();

    for rule in rules {
        let has_any = facts_by_source
            .get(&rule.source)
            .is_some_and(|facts| facts.iter().any(|fact| fact.fact_name == rule.fact));

        if has_any {
            continue;
        }

        diagnostics.push(Diagnostic {
            rule_id: rule.id,
            severity: rule.severity,
            location: None,
            message: rule.message.render_values(&empty),
            why: rule.why.as_ref().map(|tpl| tpl.render_values(&empty)),
            fix: None,
        });
    }

    diagnostics
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::evaluate_require_any;
    use crate::{
        CrossSourceRules, Interner, TestFailure, TestOutcome, lower_derived_rules, lower_require_any_rules,
        lower_source, parse_definition_file, run_multi_tests_with_rules,
    };

    #[test]
    fn evaluate_require_any_missing_source_emits_unlocated_diagnostic() {
        // Arrange.
        let def = r#"
source License from "**/LICENSE" {
  fact File per file
}
error MISSING_LICENSE
  require any License.File
  message "The repository has no LICENSE file."
  why "Include a license."
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();

        let rules = lower_require_any_rules(&parsed.require_any_rules, &plans, &[], &mut interner).unwrap();

        // Act.
        let diagnostics = evaluate_require_any(&rules, &BTreeMap::new());

        // Assert.
        assert_eq!(diagnostics.len(), 1);
        assert!(diagnostics[0].location.is_none());
        assert_eq!(diagnostics[0].message, "The repository has no LICENSE file.");
        assert_eq!(diagnostics[0].why.as_deref(), Some("Include a license."));
    }

    #[test]
    fn lower_require_any_rejects_fact_field_placeholder_in_message_and_why() {
        // Arrange.
        let def = r#"
source License from "**/LICENSE" {
  fact File per file
}
error MISSING_LICENSE
  require any License.File
  message "Missing {file.path}."
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();

        // Act.
        let err = lower_require_any_rules(&parsed.require_any_rules, &plans, &[], &mut interner).unwrap_err();

        // Assert.
        assert!(err.message.contains("unknown placeholder '{file.path}'"));
    }

    #[test]
    fn run_multi_tests_expect_rule_without_line_passes_and_rejects_located_hits() {
        // Arrange.
        let def = r#"
source License from "**/LICENSE" {
  fact File per file
  warn FOUND for each f in File message "Found."
}
error MISSING_LICENSE
  require any License.File
  message "No license."

test "missing passes" {
  file "notes.txt" = """hello""";
  expect MISSING_LICENSE
}
test "present fails wrong expectation" {
  file "LICENSE" = """""";
  expect FOUND
}
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();

        let derives = lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
        let require_any = lower_require_any_rules(&parsed.require_any_rules, &plans, &derives, &mut interner).unwrap();
        let rules = CrossSourceRules {
            cross_plan: None,
            derives: &derives,
            joins: &[],
            groups: &[],
            queries: &[],
            require_any: &require_any,
        };

        // Act.
        let results = run_multi_tests_with_rules(&plans, rules, &parsed.multi_tests, &interner);

        // Assert.
        assert_eq!(results[0].outcome, TestOutcome::Passed);
        assert_eq!(
            results[1].outcome,
            TestOutcome::Failed(TestFailure::UnexpectedLine {
                rule_id: "FOUND".to_string(),
                actual_lines: vec![1],
            })
        );
    }
}
