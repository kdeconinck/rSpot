// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Compiles virtual definition suites and schedules browser operations entirely in memory.
use std::collections::{BTreeMap, BTreeSet};

use rspot_core::{
    CompiledDefine, CompiledFileSet, CrossEvalPlan, CrossSourceRules, DefineEnv, DefineExpansion, DerivedRule,
    ErrorOrigin, EvalError, FactInstance, FileSetEnv, GroupRule, Interner, JoinRule, LocatedLowerError, MultiTestAst,
    QueryRule, RequireAnyRule, SourcePlan, SourceTable, Span, TestAst, collect_define_expansions, evaluate_cross_plan,
    evaluate_deferred_fact_rules, evaluate_groups, evaluate_joins, evaluate_queries, evaluate_require_any,
    evaluate_source_with_facts, evaluate_unique, extract_facts, filter_suppressed_diagnostics_detailed,
    lower_cross_fact_plan_located, lower_derived_rules_located_with_defines, lower_group_rules_with_defines,
    lower_join_rules_with_defines, lower_query_rules_with_defines, lower_require_any_rules, lower_source_with_defines,
    parse_definition_file, run_multi_tests_with_rules, run_tests_on_plans, trace_groups, trace_joins, trace_unique,
};

use crate::{DefinitionProject, definitions, json, report};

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
        let ast = parse_definition_file(text).map_err(|err| definition_error(&err.message, err.span))?;
        if let Some(import) = ast.imports.first() {
            return Err(definition_error(
                "Browser definitions must be self-contained",
                import.span,
            ));
        }
        Self::compile_files(vec![definitions::DefinitionFile { path: None, ast }])
    }

    pub(crate) fn compile_project(project: &DefinitionProject<'_>) -> Result<Self, Vec<String>> {
        Self::compile_files(definitions::load(project)?)
    }

    fn compile_files(files: Vec<definitions::DefinitionFile>) -> Result<Self, Vec<String>> {
        let imports = collect_imports(&files);
        let envs = compile_global_envs(&files)?;
        let mut interner = Interner::new();
        let (plans, source_files) = lower_sources(&files, &envs.file_sets, &envs.defines, &mut interner)?;
        let (derives, cross_plan, all_derives) =
            lower_derives_and_cross_plan(&files, &envs, &plans, &source_files, &interner)?;
        let expansions = collect_expansions(&files, &all_derives, &envs.defines);
        let cross = lower_cross_rules(files, &plans, &derives, &envs.defines, &mut interner)?;

        Ok(Self {
            imports,
            defines: envs.defines.defs().to_vec(),
            file_sets: envs.file_sets.sets().to_vec(),
            expansions,
            tests: cross.tests,
            multi_tests: cross.multi_tests,
            plans,
            derives,
            cross_plan,
            joins: cross.joins,
            groups: cross.groups,
            queries: cross.queries,
            require_any: cross.require_any,
            interner,
        })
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

        let mut diagnostics = Vec::new();
        let mut errors = Vec::new();
        let mut facts_by_source = self.evaluate_source_plans(
            sources,
            has_cross_source,
            has_cross_computed,
            &mut diagnostics,
            &mut errors,
        );
        self.evaluate_cross_analysis(
            has_cross_computed,
            has_deferred_rules,
            &mut facts_by_source,
            &mut diagnostics,
            &mut errors,
        );
        if !errors.is_empty() {
            return Err(self.eval_errors(errors));
        }

        Ok(self.encode_analysis_response(diagnostics, sources))
    }

    fn evaluate_source_plans(
        &self,
        sources: &SourceTable,
        has_cross_source: bool,
        has_cross_computed: bool,
        diagnostics: &mut Vec<rspot_core::Diagnostic>,
        errors: &mut Vec<EvalError>,
    ) -> BTreeMap<String, Vec<FactInstance>> {
        let mut facts_by_source = BTreeMap::new();
        for plan in &self.plans {
            let need_facts = !plan.unique_rules.is_empty() || has_cross_source;
            let mut facts = Vec::new();
            for file in sources.iter().filter(|file| plan.matches_path(file.path())) {
                match evaluate_source_with_facts(plan, file, need_facts) {
                    Ok(result) => {
                        diagnostics.extend(result.diagnostics);
                        facts.extend(result.facts);
                    }
                    Err(found) => errors.extend(found),
                }
            }
            if !has_cross_computed {
                collect(evaluate_unique(plan, &facts), diagnostics, errors);
            }
            facts_by_source.insert(self.interner.resolve(plan.name).to_string(), facts);
        }

        facts_by_source
    }

    fn evaluate_cross_analysis(
        &self,
        has_cross_computed: bool,
        has_deferred_rules: bool,
        facts_by_source: &mut BTreeMap<String, Vec<FactInstance>>,
        diagnostics: &mut Vec<rspot_core::Diagnostic>,
        errors: &mut Vec<EvalError>,
    ) {
        if !self.cross_plan.is_empty()
            && let Err(found) = evaluate_cross_plan(&self.cross_plan, &self.plans, &self.derives, facts_by_source)
        {
            errors.extend(found);
        }
        if has_cross_computed {
            for plan in &self.plans {
                if let Some(facts) = facts_by_source.get(self.interner.resolve(plan.name)) {
                    collect(evaluate_unique(plan, facts), diagnostics, errors);
                }
            }
        }
        if has_deferred_rules {
            let found = evaluate_deferred_fact_rules(&self.plans, &self.interner, facts_by_source);
            collect(found, diagnostics, errors);
        }
        collect(evaluate_joins(&self.joins, facts_by_source), diagnostics, errors);
        collect(evaluate_groups(&self.groups, facts_by_source), diagnostics, errors);
        collect(evaluate_queries(&self.queries, facts_by_source), diagnostics, errors);
        diagnostics.extend(evaluate_require_any(&self.require_any, facts_by_source));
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

fn collect_imports(files: &[definitions::DefinitionFile]) -> Vec<ImportEntry> {
    files
        .iter()
        .map(|file| ImportEntry {
            path: file.path.clone().unwrap_or_else(|| "rules.rspot".to_string()),
            imports: file.ast.imports.iter().map(|entry| entry.value.clone()).collect(),
        })
        .collect()
}

struct GlobalEnvs {
    defines: DefineEnv,
    file_sets: FileSetEnv,
    define_files: Vec<usize>,
    file_set_files: Vec<usize>,
}

fn compile_global_envs(files: &[definitions::DefinitionFile]) -> Result<GlobalEnvs, Vec<String>> {
    let mut all_defines = Vec::new();
    let mut define_files = Vec::new();
    let mut all_file_sets = Vec::new();
    let mut file_set_files = Vec::new();
    for (file_idx, file) in files.iter().enumerate() {
        for decl in &file.ast.defines {
            all_defines.push(decl.clone());
            define_files.push(file_idx);
        }
        for decl in &file.ast.file_sets {
            all_file_sets.push(decl.clone());
            file_set_files.push(file_idx);
        }
    }
    let origins = ErrorFiles {
        sources: &[],
        derives: &[],
        defines: &define_files,
        file_sets: &file_set_files,
    };
    let defines = DefineEnv::compile(&all_defines).map_err(|err| located_error(files, &origins, &err))?;
    let file_sets = FileSetEnv::compile(&all_file_sets).map_err(|err| located_error(files, &origins, &err))?;

    Ok(GlobalEnvs {
        defines,
        file_sets,
        define_files,
        file_set_files,
    })
}

fn lower_sources(
    files: &[definitions::DefinitionFile],
    file_sets: &FileSetEnv,
    defines: &DefineEnv,
    interner: &mut Interner,
) -> Result<(Vec<SourcePlan>, Vec<usize>), Vec<String>> {
    let mut plans = Vec::new();
    let mut source_files = Vec::new();
    let mut names = BTreeSet::new();
    for (file_idx, file) in files.iter().enumerate() {
        for source in file.ast.all_sources() {
            if !names.insert(source.name.clone()) {
                return Err(definitions::error(
                    file.path.as_deref(),
                    "Duplicate source name",
                    Some(source.name_span),
                ));
            }
            let resolved = file_sets
                .resolve_source(source)
                .map_err(|err| definitions::error(file.path.as_deref(), &err.message, Some(err.span)))?;
            let plan = lower_source_with_defines(&resolved, defines, interner)
                .map_err(|err| definitions::error(file.path.as_deref(), &err.message, Some(err.span)))?;
            plans.push(plan);
            source_files.push(file_idx);
        }
    }

    Ok((plans, source_files))
}

fn lower_derives_and_cross_plan(
    files: &[definitions::DefinitionFile],
    envs: &GlobalEnvs,
    plans: &[SourcePlan],
    source_files: &[usize],
    interner: &Interner,
) -> Result<(Vec<DerivedRule>, CrossEvalPlan, Vec<rspot_core::DeriveRuleAst>), Vec<String>> {
    let mut all_derives = Vec::new();
    let mut derive_ast_files = Vec::new();
    for (file_idx, file) in files.iter().enumerate() {
        for rule in &file.ast.derive_rules {
            all_derives.push(rule.clone());
            derive_ast_files.push(file_idx);
        }
    }
    let derive_origins = ErrorFiles {
        sources: source_files,
        derives: &derive_ast_files,
        defines: &envs.define_files,
        file_sets: &envs.file_set_files,
    };
    let (derives, derive_order) =
        lower_derived_rules_located_with_defines(&all_derives, plans, &envs.defines, interner)
            .map_err(|err| located_error(files, &derive_origins, &err))?;
    let derive_files: Vec<usize> = derive_order.into_iter().map(|idx| derive_ast_files[idx]).collect();
    let cross_origins = ErrorFiles {
        sources: source_files,
        derives: &derive_files,
        defines: &envs.define_files,
        file_sets: &envs.file_set_files,
    };
    let cross_plan = lower_cross_fact_plan_located(plans, &derives, interner)
        .map_err(|err| located_error(files, &cross_origins, &err))?;

    Ok((derives, cross_plan, all_derives))
}

fn collect_expansions(
    files: &[definitions::DefinitionFile],
    all_derives: &[rspot_core::DeriveRuleAst],
    defines: &DefineEnv,
) -> Vec<DefineExpansion> {
    let mut all_source_asts = Vec::new();
    let mut all_joins = Vec::new();
    let mut all_groups = Vec::new();
    let mut all_queries = Vec::new();
    for file in files {
        all_source_asts.extend(file.ast.all_sources());
        all_joins.extend(file.ast.join_rules.iter().cloned());
        all_groups.extend(file.ast.group_rules.iter().cloned());
        all_queries.extend(file.ast.query_rules.iter().cloned());
    }

    collect_define_expansions(
        &all_source_asts,
        all_derives,
        &all_joins,
        &all_groups,
        &all_queries,
        defines,
    )
}

struct LoweredCrossRules {
    joins: Vec<JoinRule>,
    groups: Vec<GroupRule>,
    queries: Vec<QueryRule>,
    require_any: Vec<RequireAnyRule>,
    tests: Vec<TestAst>,
    multi_tests: Vec<MultiTestAst>,
}

fn lower_cross_rules(
    files: Vec<definitions::DefinitionFile>,
    plans: &[SourcePlan],
    derives: &[DerivedRule],
    defines: &DefineEnv,
    interner: &mut Interner,
) -> Result<LoweredCrossRules, Vec<String>> {
    let mut joins = Vec::new();
    let mut groups = Vec::new();
    let mut queries = Vec::new();
    let mut require_any = Vec::new();
    let mut tests = Vec::new();
    let mut multi_tests = Vec::new();
    for file in files {
        let path = file.path.as_deref();
        joins.extend(
            lower_join_rules_with_defines(&file.ast.join_rules, plans, derives, defines, interner)
                .map_err(|err| definitions::error(path, &err.message, Some(err.span)))?,
        );
        groups.extend(
            lower_group_rules_with_defines(&file.ast.group_rules, plans, derives, defines, interner)
                .map_err(|err| definitions::error(path, &err.message, Some(err.span)))?,
        );
        queries.extend(
            lower_query_rules_with_defines(&file.ast.query_rules, plans, derives, defines, interner)
                .map_err(|err| definitions::error(path, &err.message, Some(err.span)))?,
        );
        require_any.extend(
            lower_require_any_rules(&file.ast.require_any_rules, plans, derives, interner)
                .map_err(|err| definitions::error(path, &err.message, Some(err.span)))?,
        );
        tests.extend(file.ast.tests);
        multi_tests.extend(file.ast.multi_tests);
    }

    Ok(LoweredCrossRules {
        joins,
        groups,
        queries,
        require_any,
        tests,
        multi_tests,
    })
}

fn definition_error(message: &str, span: Span) -> Vec<String> {
    vec![report::error("definition", message, Some(span))]
}

struct ErrorFiles<'a> {
    sources: &'a [usize],
    derives: &'a [usize],
    defines: &'a [usize],
    file_sets: &'a [usize],
}

fn located_error(
    files: &[definitions::DefinitionFile],
    origins: &ErrorFiles<'_>,
    err: &LocatedLowerError,
) -> Vec<String> {
    let file_idx = match err.origin {
        ErrorOrigin::Source(idx) => origins.sources[idx],
        ErrorOrigin::Derive(idx) => origins.derives[idx],
        ErrorOrigin::Define(idx) => origins.defines[idx],
        ErrorOrigin::FileSet(idx) => origins.file_sets[idx],
    };
    definitions::error(
        files[file_idx].path.as_deref(),
        &err.error.message,
        Some(err.error.span),
    )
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
