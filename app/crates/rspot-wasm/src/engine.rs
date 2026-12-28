// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Compiles self-contained suites and schedules browser operations entirely in memory.
use std::collections::{BTreeMap, BTreeSet};

use rspot_core::{
    DefinitionAst, EvalError, FactInstance, Interner, JoinRule, SourcePlan, SourceTable, Span, evaluate_joins,
    evaluate_source_with_facts, evaluate_unique, lower_join_rules, lower_source, parse_definition_file,
    run_multi_tests, run_tests_on_plans,
};

use crate::{json, report};

pub(crate) struct Engine {
    ast: DefinitionAst,
    plans: Vec<SourcePlan>,
    joins: Vec<JoinRule>,
    interner: Interner,
}

impl Engine {
    pub(crate) fn compile(text: &str) -> Result<Self, Vec<String>> {
        let ast = parse_definition_file(text).map_err(|err| definition_error(&err.message, err.span))?;
        if let Some(import) = ast.imports.first() {
            return Err(definition_error(
                "Browser definitions must be self-contained",
                import.span,
            ));
        }
        let mut interner = Interner::new();
        let mut plans = Vec::new();
        let mut names = BTreeSet::new();
        for source in ast.all_sources() {
            if !names.insert(&source.name) {
                return Err(definition_error("Duplicate source name", source.name_span));
            }
            plans.push(lower_source(source, &mut interner).map_err(|err| definition_error(&err.message, err.span))?);
        }
        let joins = lower_join_rules(&ast.join_rules, &plans, &mut interner)
            .map_err(|err| definition_error(&err.message, err.span))?;
        Ok(Self {
            ast,
            plans,
            joins,
            interner,
        })
    }

    pub(crate) fn execute(&self, operation: &str, files: &[(&str, &str)]) -> Result<String, Vec<String>> {
        let sources = virtual_files(files)?;
        match operation {
            "test" => Ok(self.tests()),
            "analyze" => self.analyze(&sources),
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

    fn tests(&self) -> String {
        let mut results = run_tests_on_plans(&self.plans, &self.ast.tests, &self.interner);
        results.extend(run_multi_tests(
            &self.plans,
            &self.joins,
            &self.ast.multi_tests,
            &self.interner,
        ));
        json::array(results.iter().map(report::test))
    }

    fn analyze(&self, sources: &SourceTable) -> Result<String, Vec<String>> {
        let mut diagnostics = Vec::new();
        let mut facts_by_source: BTreeMap<String, Vec<FactInstance>> = BTreeMap::new();
        let mut errors = Vec::new();
        for plan in &self.plans {
            let mut facts = Vec::new();
            for file in sources.iter().filter(|file| plan.matches_path(file.path())) {
                match evaluate_source_with_facts(plan, file, !plan.unique_rules.is_empty() || !self.joins.is_empty()) {
                    Ok(result) => {
                        diagnostics.extend(result.diagnostics);
                        facts.extend(result.facts);
                    }
                    Err(found) => errors.extend(found),
                }
            }
            collect(evaluate_unique(plan, &facts), &mut diagnostics, &mut errors);
            facts_by_source.insert(self.interner.resolve(plan.name).to_string(), facts);
        }
        collect(
            evaluate_joins(&self.joins, &facts_by_source),
            &mut diagnostics,
            &mut errors,
        );
        if !errors.is_empty() {
            return Err(self.eval_errors(errors));
        }
        diagnostics.sort_by(|a, b| {
            sources
                .get(a.source)
                .path()
                .cmp(sources.get(b.source).path())
                .then_with(|| a.span.start.cmp(&b.span.start))
                .then_with(|| self.interner.resolve(a.rule_id).cmp(self.interner.resolve(b.rule_id)))
        });
        Ok(json::array(diagnostics.iter().map(|entry| {
            report::diagnostic(entry, sources.get(entry.source), &self.interner)
        })))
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

fn definition_error(message: &str, span: Span) -> Vec<String> {
    vec![report::error("definition", message, Some(span))]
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

fn collect<T>(result: Result<Vec<T>, Vec<EvalError>>, output: &mut Vec<T>, errors: &mut Vec<EvalError>) {
    match result {
        Ok(found) => output.extend(found),
        Err(found) => errors.extend(found),
    }
}
