// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Executes inline multi-file `test` blocks across one or more [`SourcePlan`]s and [`JoinRule`]s.
use std::collections::BTreeMap;

use super::run::check_expect;
use super::{TestOutcome, TestResult};
use crate::{
    CrossEvalPlan, DerivedRule, FactInstance, GroupRule, Interner, JoinRule, MultiTestAst, QueryRule, RequireAnyRule,
    SourcePlan, SourceTable, evaluate_cross_plan, evaluate_deferred_fact_rules, evaluate_derives, evaluate_groups,
    evaluate_joins, evaluate_queries, evaluate_require_any, evaluate_source, evaluate_unique, extract_facts,
    filter_suppressed_diagnostics,
};

/// Cross-source rules evaluated after all sources finish extracting facts in a multi-file test.
#[derive(Clone, Copy)]
pub struct CrossSourceRules<'a> {
    /// Unified topological plan for deferred cross-fact computed fields and `derive` rules.
    pub cross_plan: Option<&'a CrossEvalPlan>,

    /// Lowered `derive` join rules evaluated in topological order.
    pub derives: &'a [DerivedRule],

    /// Lowered `require` / `forbid` join rules.
    pub joins: &'a [JoinRule],

    /// Lowered `group ... by (...)` rules.
    pub groups: &'a [GroupRule],

    /// Lowered top-level `for each` query rules.
    pub queries: &'a [QueryRule],

    /// Lowered top-level `require any <Source>.<Fact>` rules.
    pub require_any: &'a [RequireAnyRule],
}

/// Executes each multi-file test in `tests` against all `plans`, `joins`, and `groups` in memory.
pub fn run_multi_tests(
    plans: &[SourcePlan],
    joins: &[JoinRule],
    groups: &[GroupRule],
    tests: &[MultiTestAst],
    interner: &Interner,
) -> Vec<TestResult> {
    let rules = CrossSourceRules {
        cross_plan: None,
        derives: &[],
        joins,
        groups,
        queries: &[],
        require_any: &[],
    };

    run_multi_tests_with_rules(plans, rules, tests, interner)
}

/// Executes each multi-file test in `tests` against all `plans` and cross-source `rules` in memory.
pub fn run_multi_tests_with_rules(
    plans: &[SourcePlan],
    rules: CrossSourceRules<'_>,
    tests: &[MultiTestAst],
    interner: &Interner,
) -> Vec<TestResult> {
    tests
        .iter()
        .map(|test| TestResult {
            name: test.name.clone(),
            outcome: evaluate_multi_outcome(plans, rules, test, interner),
        })
        .collect()
}

fn evaluate_multi_outcome(
    plans: &[SourcePlan],
    rules: CrossSourceRules<'_>,
    test: &MultiTestAst,
    interner: &Interner,
) -> TestOutcome {
    let mut sources = SourceTable::new();
    let file_ids: Vec<_> = test
        .files
        .iter()
        .map(|file| sources.add(file.path.as_str(), file.input.as_str()))
        .collect();

    let mut state = MultiEvalState::default();
    let flags = CrossSourceFlags::detect(plans, rules);
    let file_set = TestFileSet {
        sources: &sources,
        file_ids: &file_ids,
    };

    state.evaluate_plans(plans, &file_set, flags, interner);
    state.evaluate_cross_source(plans, rules, flags, interner);

    if !state.errors.is_empty() {
        let formatted = state
            .errors
            .iter()
            .map(|err| format!("{}: {}", err.display_subject(interner), err.message))
            .collect();

        return TestOutcome::Failed(super::TestFailure::EvaluationFailed { errors: formatted });
    }

    filter_suppressed_diagnostics(&mut state.diagnostics, plans, &sources, interner);
    sort_diagnostics(&mut state.diagnostics, &sources, interner);

    check_expect(&state.diagnostics, &sources, interner, &test.expect)
}

#[derive(Clone, Copy)]
struct CrossSourceFlags {
    has_cross_computed: bool,
    has_deferred_rules: bool,
    has_any: bool,
}

impl CrossSourceFlags {
    fn detect(plans: &[SourcePlan], rules: CrossSourceRules<'_>) -> Self {
        let has_cross_computed = plans.iter().any(SourcePlan::has_cross_computed);
        let has_deferred_rules = plans
            .iter()
            .any(|plan| plan.fact_rules.iter().any(|rule| rule.deferred));

        let has_any = has_cross_computed
            || has_deferred_rules
            || !rules.derives.is_empty()
            || !rules.joins.is_empty()
            || !rules.groups.is_empty()
            || !rules.queries.is_empty()
            || !rules.require_any.is_empty();

        Self {
            has_cross_computed,
            has_deferred_rules,
            has_any,
        }
    }
}

#[derive(Default)]
struct MultiEvalState {
    diagnostics: Vec<crate::Diagnostic>,
    errors: Vec<crate::EvalError>,
    facts_by_source: BTreeMap<String, Vec<FactInstance>>,
}

struct TestFileSet<'a> {
    sources: &'a SourceTable,
    file_ids: &'a [crate::SourceId],
}

enum FactCollection {
    Skip,
    Collect,
}

impl MultiEvalState {
    fn record<T>(
        &mut self,
        result: Result<Vec<T>, Vec<crate::EvalError>>,
        target: impl FnOnce(&mut Self) -> &mut Vec<T>,
    ) {
        match result {
            Ok(found) => target(self).extend(found),
            Err(found) => self.errors.extend(found),
        }
    }

    fn evaluate_plans(
        &mut self,
        plans: &[SourcePlan],
        file_set: &TestFileSet<'_>,
        flags: CrossSourceFlags,
        interner: &Interner,
    ) {
        for plan in plans {
            let source_name = interner.resolve(plan.name).to_string();
            let collection = if !plan.unique_rules.is_empty() || flags.has_any {
                FactCollection::Collect
            } else {
                FactCollection::Skip
            };

            let plan_facts = self.evaluate_plan_files(plan, file_set, collection);

            if !flags.has_cross_computed && !plan.unique_rules.is_empty() {
                self.record(evaluate_unique(plan, &plan_facts), |state| &mut state.diagnostics);
            }

            self.facts_by_source.insert(source_name, plan_facts);
        }
    }

    fn evaluate_plan_files(
        &mut self,
        plan: &SourcePlan,
        file_set: &TestFileSet<'_>,
        collection: FactCollection,
    ) -> Vec<FactInstance> {
        let mut plan_facts = Vec::new();

        for &source_id in file_set.file_ids {
            let file = file_set.sources.get(source_id);

            if !plan.matches_path(file.path()) {
                continue;
            }

            self.record(evaluate_source(plan, file), |state| &mut state.diagnostics);

            if matches!(collection, FactCollection::Collect) {
                match extract_facts(plan, file) {
                    Ok(found) => plan_facts.extend(found),
                    Err(found) => self.errors.extend(found),
                }
            }
        }

        plan_facts
    }

    fn evaluate_cross_source(
        &mut self,
        plans: &[SourcePlan],
        rules: CrossSourceRules<'_>,
        flags: CrossSourceFlags,
        interner: &Interner,
    ) {
        if let Some(cross_plan) = rules.cross_plan {
            if !cross_plan.is_empty()
                && let Err(found) = evaluate_cross_plan(cross_plan, plans, rules.derives, &mut self.facts_by_source)
            {
                self.errors.extend(found);
            }
        } else if !rules.derives.is_empty()
            && let Err(found) = evaluate_derives(rules.derives, &mut self.facts_by_source)
        {
            self.errors.extend(found);
        }

        if flags.has_cross_computed {
            self.evaluate_deferred_unique(plans, interner);
        }

        if flags.has_deferred_rules {
            let result = evaluate_deferred_fact_rules(plans, interner, &self.facts_by_source);

            self.record(result, |state| &mut state.diagnostics);
        }

        if !rules.joins.is_empty() {
            self.record(evaluate_joins(rules.joins, &self.facts_by_source), |state| {
                &mut state.diagnostics
            });
        }

        if !rules.groups.is_empty() {
            self.record(evaluate_groups(rules.groups, &self.facts_by_source), |state| {
                &mut state.diagnostics
            });
        }

        if !rules.queries.is_empty() {
            self.record(evaluate_queries(rules.queries, &self.facts_by_source), |state| {
                &mut state.diagnostics
            });
        }

        if !rules.require_any.is_empty() {
            self.diagnostics
                .extend(evaluate_require_any(rules.require_any, &self.facts_by_source));
        }
    }

    fn evaluate_deferred_unique(&mut self, plans: &[SourcePlan], interner: &Interner) {
        for plan in plans {
            if plan.unique_rules.is_empty() {
                continue;
            }

            let source_name = interner.resolve(plan.name);
            let Some(plan_facts) = self.facts_by_source.get(source_name) else {
                continue;
            };

            match evaluate_unique(plan, plan_facts) {
                Ok(found) => self.diagnostics.extend(found),
                Err(found) => self.errors.extend(found),
            }
        }
    }
}

fn sort_diagnostics(diagnostics: &mut [crate::Diagnostic], sources: &SourceTable, interner: &Interner) {
    diagnostics.sort_by(|a, b| {
        let key_a = a.location.map(|loc| (sources.get(loc.source).path(), loc.span.start));
        let key_b = b.location.map(|loc| (sources.get(loc.source).path(), loc.span.start));

        key_a
            .cmp(&key_b)
            .then_with(|| interner.resolve(a.rule_id).cmp(interner.resolve(b.rule_id)))
    });
}

#[cfg(test)]
mod tests {
    use super::run_multi_tests;
    use crate::{
        Interner, TestFailure, TestOutcome, lower_group_rules, lower_join_rules, lower_source, parse_definition_file,
    };

    fn run_multi(definition: &str) -> Vec<crate::TestResult> {
        let parsed = parse_definition_file(definition).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|source| lower_source(source, &mut interner).unwrap())
            .collect();

        let joins = lower_join_rules(&parsed.join_rules, &plans, &mut interner).unwrap();
        let groups = lower_group_rules(&parsed.group_rules, &plans, &mut interner).unwrap();

        run_multi_tests(&plans, &joins, &groups, &parsed.multi_tests, &interner)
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

    #[test]
    fn run_multi_tests_group_rule_flags_package_without_allow_once() {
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

test "Flags package without allow across files" {
  file "billing/a.policy" = """
    package billing
  """;
  file "billing/b.policy" = """
    package billing
  """;
  file "auth/c.policy" = """
    package auth
    allow if { true }
  """;
  expect PACKAGE_NO_ALLOW at 1
}
"#;

        // Act.
        let results = run_multi(def);

        // Assert.
        assert_eq!(results[0].outcome, TestOutcome::Passed);
    }

    #[test]
    fn run_multi_tests_chained_derive_left_join_passes_when_expected() {
        // Arrange.
        let def = r#"
source Routes from "**/*.routes" {
  fact Route match "route" path:ident handler:ident
}

source Handlers from "**/*.handlers" {
  fact Handler match "handler" name:ident service:ident
}

source Services from "**/*.services" {
  fact Service match "service" name:ident owner:ident
}

derive Flow.RouteHandler from Routes.Route
  join Handlers.Handler as h on (handler == name)

derive Flow.RouteService from Flow.RouteHandler
  left join Services.Service as s on (h.service == name)

error UNOWNED_ROUTE
  for each r in Flow.RouteService
  where !r.s.matched
  message "Route '{r.path}' has unowned service '{r.h.service}'."

test "Flags route whose handler targets an unknown service" {
  file "api.routes" = """
    route users GetUsers
    route health Ping
  """;
  file "api.handlers" = """
    handler GetUsers UserSvc
    handler Ping MissingSvc
  """;
  file "api.services" = """
    service UserSvc platform
  """;
  expect UNOWNED_ROUTE at 2
}
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|source| lower_source(source, &mut interner).unwrap())
            .collect();

        let derives = crate::lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
        let joins = crate::lower_join_rules_with_derived(&parsed.join_rules, &plans, &derives, &mut interner).unwrap();
        let groups =
            crate::lower_group_rules_with_derived(&parsed.group_rules, &plans, &derives, &mut interner).unwrap();
        let queries = crate::lower_query_rules(&parsed.query_rules, &plans, &derives, &mut interner).unwrap();
        let cross_plan = crate::lower_cross_fact_plan(&plans, &derives, &interner).unwrap();
        let rules = super::CrossSourceRules {
            cross_plan: Some(&cross_plan),
            derives: &derives,
            joins: &joins,
            groups: &groups,
            queries: &queries,
            require_any: &[],
        };

        // Act.
        let results = super::run_multi_tests_with_rules(&plans, rules, &parsed.multi_tests, &interner);

        // Assert.
        assert_eq!(results[0].outcome, TestOutcome::Passed);
    }

    #[test]
    fn run_multi_tests_with_rules_evaluates_cross_fact_computed_fields() {
        // Arrange.
        let def = r#"
source Routes from "**/*.api" {
  fact Route match verb:ident path:ident {
    has_doc = exists matching Docs.Doc on (verb, path)
    owner = lookup(matching Docs.Doc on (verb, path), owner)
  }
  warn UNDOCUMENTED for each r in Route where !r.has_doc message "Undocumented {r.verb} {r.path}."
}
source Docs from "**/*.md" {
  fact Doc match verb:ident path:ident owner:ident
}

test "Flags route missing doc via cross-fact computed field" {
  file "routes.api" = """
    GET users
    POST orders
  """;
  file "docs.md" = """
    GET users teamA
  """;
  expect UNDOCUMENTED at 2
}
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|source| lower_source(source, &mut interner).unwrap())
            .collect();

        let derives = crate::lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
        let cross_plan = crate::lower_cross_fact_plan(&plans, &derives, &interner).unwrap();
        let rules = super::CrossSourceRules {
            cross_plan: Some(&cross_plan),
            derives: &derives,
            joins: &[],
            groups: &[],
            queries: &[],
            require_any: &[],
        };

        // Act.
        let results = super::run_multi_tests_with_rules(&plans, rules, &parsed.multi_tests, &interner);

        // Assert.
        assert_eq!(results[0].outcome, TestOutcome::Passed);
    }

    #[test]
    fn run_multi_tests_inline_suppression_silences_unique_diagnostic() {
        // Arrange.
        let def = r#"
source Api from "**/*.api" {
  ignore comments "//"
  fact Endpoint match verb:ident path:ident
  error DUP_ENDPOINT unique Endpoint by (verb, path) message "Duplicate {verb} {path}."
}

test "Suppresses duplicate route" {
  file "a.api" = """
    GET users
  """;
  file "b.api" = """
    GET users // spot:ignore DUP_ENDPOINT -- alias
  """;
  expect none
}
"#;

        // Act.
        let results = run_multi(def);

        // Assert.
        assert_eq!(results[0].outcome, TestOutcome::Passed);
    }
}
