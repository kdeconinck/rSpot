// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Runtime execution and scheduling for compiled virtual definition suites.
mod compile;

use std::collections::{BTreeMap, BTreeSet};

use rspot_core::{
    CompiledDefine, CompiledFileSet, CrossEvalPlan, CrossSourceRules, DefineExpansion, DerivedRule, EvalError,
    FactInstance, GroupRule, Interner, JoinRule, MultiTestAst, QueryRule, RequireAnyRule, SourcePlan, SourceTable,
    TestAst, evaluate_cross_plan, evaluate_deferred_fact_rules, evaluate_groups, evaluate_joins, evaluate_queries,
    evaluate_require_any, evaluate_source_with_facts, evaluate_unique, extract_facts,
    filter_suppressed_diagnostics_detailed, run_multi_tests_with_rules, run_tests_on_plans, trace_groups, trace_joins,
    trace_unique,
};

use crate::{DefinitionProject, json, report};

pub(crate) struct ImportEntry {
    pub path: String,
    pub imports: Vec<String>,
}

pub(crate) struct Engine {
    imports: Vec<ImportEntry>,
    defines: Vec<CompiledDefine>,
    file_sets: Vec<CompiledFileSet>,
    expansions: Vec<DefineExpansion>,
    tests: Vec<TestAst>,
    multi_tests: Vec<MultiTestAst>,
    plans: Vec<SourcePlan>,
    derives: Vec<DerivedRule>,
    cross_plan: CrossEvalPlan,
    joins: Vec<JoinRule>,
    groups: Vec<GroupRule>,
    queries: Vec<QueryRule>,
    require_any: Vec<RequireAnyRule>,
    interner: Interner,
}

impl Engine {
    pub(crate) fn compile(text: &str) -> Result<Self, Vec<String>> {
        compile::compile_single(text)
    }

    pub(crate) fn compile_project(project: &DefinitionProject<'_>) -> Result<Self, Vec<String>> {
        compile::compile_project(project)
    }

    pub(crate) fn execute(&self, operation: &str, files: &[(&str, &str)]) -> Result<String, Vec<String>> {
        let sources = virtual_files(files)?;
        match operation {
            "test" => Ok(self.tests()),
            "plan" => Ok(report::plan(&report::PlanReport {
                imports: &self.imports,
                defines: &self.defines,
                file_sets: &self.file_sets,
                expansions: &self.expansions,
                plans: &self.plans,
                derives: &self.derives,
                cross_plan: &self.cross_plan,
                joins: &self.joins,
                groups: &self.groups,
                queries: &self.queries,
                require_any: &self.require_any,
                interner: &self.interner,
            })),
            "analyze" => self.analyze(&sources).map(|(body, _)| body),
            "suppressed" => self.analyze(&sources).map(|(_, suppressed)| suppressed),
            "inspectAll" => self.inspect_all(&sources),
            "tokenize" | "parse" | "inspect" => self.debug(operation, &sources, files.len()),
            _ => Err(vec![report::error("request", "Unknown operation", None)]),
        }
    }

    fn debug(&self, operation: &str, sources: &SourceTable, count: usize) -> Result<String, Vec<String>> {
        if count != 1 {
            return Err(vec![report::error(
                "request",
                "Debug operations require exactly one file",
                None,
            )]);
        }
        let file = sources.get(rspot_core::SourceId(0));
        let mut results = Vec::new();
        for plan in self.plans.iter().filter(|plan| plan.matches_path(file.path())) {
            let result =
                report::debug(operation, plan, file, &self.interner).map_err(|errors| self.eval_errors(errors))?;
            results.push(json::object([
                ("source", json::string(self.interner.resolve(plan.name))),
                ("data", result),
            ]));
        }
        if results.is_empty() {
            return Err(vec![report::error(
                "request",
                "No source block matches the file path",
                None,
            )]);
        }
        Ok(json::array(results))
    }

    fn inspect_all(&self, sources: &SourceTable) -> Result<String, Vec<String>> {
        let mut errors = Vec::new();
        let mut facts_by_source = self.extract_all_facts(sources, &mut errors);
        if !self.cross_plan.is_empty()
            && let Err(found) = evaluate_cross_plan(&self.cross_plan, &self.plans, &self.derives, &mut facts_by_source)
        {
            errors.extend(found);
        }
        if !errors.is_empty() {
            return Err(self.eval_errors(errors));
        }

        let (unique, groups, joins) = self.collect_all_traces(&facts_by_source, &mut errors);
        if !errors.is_empty() {
            return Err(self.eval_errors(errors));
        }

        Ok(report::inspect_all(&report::InspectAllReport {
            facts_by_source: &facts_by_source,
            unique: &unique,
            groups: &groups,
            joins: &joins,
            join_rules: &self.joins,
            interner: &self.interner,
        }))
    }

    fn extract_all_facts(
        &self,
        sources: &SourceTable,
        errors: &mut Vec<EvalError>,
    ) -> BTreeMap<String, Vec<FactInstance>> {
        let mut facts_by_source = BTreeMap::new();
        for plan in &self.plans {
            let mut facts = Vec::new();
            for file in sources.iter().filter(|file| plan.matches_path(file.path())) {
                collect(extract_facts(plan, file), &mut facts, errors);
            }
            facts.sort_by(|a, b| {
                a.file_path
                    .cmp(&b.file_path)
                    .then_with(|| a.span.start.cmp(&b.span.start))
            });
            facts_by_source.insert(self.interner.resolve(plan.name).to_string(), facts);
        }

        facts_by_source
    }

    fn collect_all_traces(
        &self,
        facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
        errors: &mut Vec<EvalError>,
    ) -> (
        Vec<rspot_core::UniqueBucket>,
        Vec<rspot_core::GroupTrace>,
        Vec<rspot_core::JoinTrace>,
    ) {
        let mut unique = Vec::new();
        for plan in &self.plans {
            if let Some(facts) = facts_by_source.get(self.interner.resolve(plan.name)) {
                collect(trace_unique(plan, facts), &mut unique, errors);
            }
        }
        let mut groups = Vec::new();
        collect(trace_groups(&self.groups, facts_by_source), &mut groups, errors);
        let mut joins = Vec::new();
        collect(trace_joins(&self.joins, facts_by_source), &mut joins, errors);

        (unique, groups, joins)
    }

    fn tests(&self) -> String {
        let mut results = run_tests_on_plans(&self.plans, &self.tests, &self.interner);
        let rules = CrossSourceRules {
            cross_plan: Some(&self.cross_plan),
            derives: &self.derives,
            joins: &self.joins,
            groups: &self.groups,
            queries: &self.queries,
            require_any: &self.require_any,
        };
        results.extend(run_multi_tests_with_rules(
            &self.plans,
            rules,
            &self.multi_tests,
            &self.interner,
        ));
        json::array(results.iter().map(report::test))
    }

    fn analyze(&self, sources: &SourceTable) -> Result<(String, String), Vec<String>> {
        let has_cross_computed = self.plans.iter().any(SourcePlan::has_cross_computed);
        let has_deferred_rules = self
            .plans
            .iter()
            .any(|plan| plan.fact_rules.iter().any(|rule| rule.deferred));
        let has_cross_source = has_cross_computed
            || has_deferred_rules
            || !self.cross_plan.is_empty()
            || !self.joins.is_empty()
            || !self.groups.is_empty()
            || !self.queries.is_empty()
            || !self.require_any.is_empty();

        let flags = CrossAnalysisFlags {
            has_cross_source,
            has_cross_computed,
            has_deferred_rules,
        };
        let mut outputs = AnalysisOutputs::default();
        let mut facts_by_source = self.evaluate_source_plans(sources, flags, &mut outputs);
        self.evaluate_cross_analysis(flags, &mut facts_by_source, &mut outputs);
        if !outputs.errors.is_empty() {
            return Err(self.eval_errors(outputs.errors));
        }

        Ok(self.encode_analysis_response(outputs.diagnostics, sources))
    }

    fn evaluate_source_plans(
        &self,
        sources: &SourceTable,
        flags: CrossAnalysisFlags,
        outputs: &mut AnalysisOutputs,
    ) -> BTreeMap<String, Vec<FactInstance>> {
        let mut facts_by_source = BTreeMap::new();
        for plan in &self.plans {
            let collection = if !plan.unique_rules.is_empty() || flags.has_cross_source {
                FactCollection::Collect
            } else {
                FactCollection::Skip
            };
            let facts = evaluate_plan_files(plan, sources, collection, outputs);
            if !flags.has_cross_computed {
                collect(
                    evaluate_unique(plan, &facts),
                    &mut outputs.diagnostics,
                    &mut outputs.errors,
                );
            }
            facts_by_source.insert(self.interner.resolve(plan.name).to_string(), facts);
        }

        facts_by_source
    }

    fn evaluate_cross_analysis(
        &self,
        flags: CrossAnalysisFlags,
        facts_by_source: &mut BTreeMap<String, Vec<FactInstance>>,
        outputs: &mut AnalysisOutputs,
    ) {
        if !self.cross_plan.is_empty()
            && let Err(found) = evaluate_cross_plan(&self.cross_plan, &self.plans, &self.derives, facts_by_source)
        {
            outputs.errors.extend(found);
        }
        if flags.has_cross_computed {
            self.evaluate_deferred_unique(facts_by_source, &mut outputs.diagnostics, &mut outputs.errors);
        }
        if flags.has_deferred_rules {
            let found = evaluate_deferred_fact_rules(&self.plans, &self.interner, facts_by_source);
            collect(found, &mut outputs.diagnostics, &mut outputs.errors);
        }
        collect(
            evaluate_joins(&self.joins, facts_by_source),
            &mut outputs.diagnostics,
            &mut outputs.errors,
        );
        collect(
            evaluate_groups(&self.groups, facts_by_source),
            &mut outputs.diagnostics,
            &mut outputs.errors,
        );
        collect(
            evaluate_queries(&self.queries, facts_by_source),
            &mut outputs.diagnostics,
            &mut outputs.errors,
        );
        outputs
            .diagnostics
            .extend(evaluate_require_any(&self.require_any, facts_by_source));
    }

    fn evaluate_deferred_unique(
        &self,
        facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
        diagnostics: &mut Vec<rspot_core::Diagnostic>,
        errors: &mut Vec<EvalError>,
    ) {
        for plan in &self.plans {
            let Some(facts) = facts_by_source.get(self.interner.resolve(plan.name)) else {
                continue;
            };
            collect(evaluate_unique(plan, facts), diagnostics, errors);
        }
    }

    fn encode_analysis_response(
        &self,
        mut diagnostics: Vec<rspot_core::Diagnostic>,
        sources: &SourceTable,
    ) -> (String, String) {
        let suppressed = filter_suppressed_diagnostics_detailed(&mut diagnostics, &self.plans, sources, &self.interner);
        diagnostics.sort_by(|a, b| {
            let key_a = a.location.map(|loc| (sources.get(loc.source).path(), loc.span.start));
            let key_b = b.location.map(|loc| (sources.get(loc.source).path(), loc.span.start));
            key_a
                .cmp(&key_b)
                .then_with(|| self.interner.resolve(a.rule_id).cmp(self.interner.resolve(b.rule_id)))
        });
        let diags_json = json::array(
            diagnostics
                .iter()
                .map(|entry| report::diagnostic(entry, sources, &self.interner)),
        );
        let suppressed_json = json::array(suppressed.iter().map(|entry| {
            let source_id = entry
                .diagnostic
                .location
                .expect("suppressed diagnostic has location")
                .source;
            report::suppressed(entry, sources.get(source_id), &self.interner)
        }));

        (diags_json, suppressed_json)
    }

    fn eval_errors(&self, errors: Vec<EvalError>) -> Vec<String> {
        errors
            .iter()
            .map(|err| {
                json::object([
                    ("kind", json::string("evaluation")),
                    ("path", json::string(&err.file_path)),
                    ("span", json::span(err.span)),
                    ("subject", json::string(err.display_subject(&self.interner))),
                    ("message", json::string(&err.message)),
                ])
            })
            .collect()
    }
}

fn virtual_files(files: &[(&str, &str)]) -> Result<SourceTable, Vec<String>> {
    let mut sources = SourceTable::new();
    let mut paths = BTreeSet::new();
    for &(path, text) in files {
        let path = path.replace('\\', "/");
        if !paths.insert(path.clone()) {
            return Err(vec![report::error("request", "Duplicate file path", None)]);
        }
        sources.add(path, text);
    }
    Ok(sources)
}

#[derive(Clone, Copy)]
struct CrossAnalysisFlags {
    has_cross_source: bool,
    has_cross_computed: bool,
    has_deferred_rules: bool,
}

#[derive(Default)]
struct AnalysisOutputs {
    diagnostics: Vec<rspot_core::Diagnostic>,
    errors: Vec<EvalError>,
}

enum FactCollection {
    Skip,
    Collect,
}

fn evaluate_plan_files(
    plan: &SourcePlan,
    sources: &SourceTable,
    collection: FactCollection,
    outputs: &mut AnalysisOutputs,
) -> Vec<FactInstance> {
    let mut facts = Vec::new();
    let include_facts = matches!(collection, FactCollection::Collect);
    for file in sources.iter().filter(|file| plan.matches_path(file.path())) {
        let result = match evaluate_source_with_facts(plan, file, include_facts) {
            Ok(result) => result,
            Err(found) => {
                outputs.errors.extend(found);
                continue;
            }
        };
        outputs.diagnostics.extend(result.diagnostics);
        facts.extend(result.facts);
    }

    facts
}

fn collect<T>(result: Result<Vec<T>, Vec<EvalError>>, output: &mut Vec<T>, errors: &mut Vec<EvalError>) {
    match result {
        Ok(found) => output.extend(found),
        Err(found) => errors.extend(found),
    }
}
