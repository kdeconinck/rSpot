// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Compilation and lowering of virtual definition suites into an executable [`Engine`].
use std::collections::BTreeSet;

use rspot_core::{
    CrossEvalPlan, DefineEnv, DefineExpansion, DerivedRule, ErrorOrigin, FileSetEnv, GroupRule, Interner, JoinRule,
    LocatedLowerError, MultiTestAst, PatternEnv, QueryRule, RequireAnyRule, SourcePlan, Span, TestAst,
    collect_define_expansions, lower_cross_fact_plan_located, lower_derived_rules_located_with_defines,
    lower_group_rules_with_defines, lower_join_rules_with_defines, lower_query_rules_with_defines,
    lower_require_any_rules, lower_source_with_defines, parse_definition_file,
};

use super::{Engine, ImportEntry};
use crate::{DefinitionProject, definitions, report};

pub(super) fn compile_single(text: &str) -> Result<Engine, Vec<String>> {
    let ast = parse_definition_file(text).map_err(|err| definition_error(&err.message, err.span))?;

    if let Some(import) = ast.imports.first() {
        return Err(definition_error(
            "Browser definitions must be self-contained",
            import.span,
        ));
    }

    compile_files(vec![definitions::DefinitionFile { path: None, ast }])
}

pub(super) fn compile_project(project: &DefinitionProject<'_>) -> Result<Engine, Vec<String>> {
    compile_files(definitions::load(project)?)
}

fn compile_files(files: Vec<definitions::DefinitionFile>) -> Result<Engine, Vec<String>> {
    let imports = collect_imports(&files);
    let envs = compile_global_envs(&files)?;
    let mut interner = Interner::new();
    let lowered_sources = lower_sources(&files, &envs.file_sets, &envs.defines, &envs.patterns, &mut interner)?;
    let (derives, cross_plan, all_derives) = lower_derives_and_cross_plan(&files, &envs, &lowered_sources, &interner)?;
    let expansions = collect_expansions(&files, &all_derives, &envs.defines);
    let cross_env = CrossRuleEnv {
        plans: &lowered_sources.plans,
        derives: &derives,
        defines: &envs.defines,
    };

    let cross = lower_cross_rules(files, &cross_env, &mut interner)?;

    Ok(Engine {
        imports,
        defines: envs.defines.defs().to_vec(),
        file_sets: envs.file_sets.sets().to_vec(),
        patterns: envs.patterns.decls().to_vec(),
        expansions,
        tests: cross.tests,
        multi_tests: cross.multi_tests,
        plans: lowered_sources.plans,
        derives,
        cross_plan,
        joins: cross.joins,
        groups: cross.groups,
        queries: cross.queries,
        require_any: cross.require_any,
        interner,
    })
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
    patterns: PatternEnv,
    define_files: Vec<usize>,
    file_set_files: Vec<usize>,
    pattern_files: Vec<usize>,
}

fn compile_global_envs(files: &[definitions::DefinitionFile]) -> Result<GlobalEnvs, Vec<String>> {
    let mut all_defines = Vec::new();
    let mut define_files = Vec::new();
    let mut all_file_sets = Vec::new();
    let mut file_set_files = Vec::new();
    let mut all_patterns = Vec::new();
    let mut pattern_files = Vec::new();

    for (file_idx, file) in files.iter().enumerate() {
        for decl in &file.ast.defines {
            all_defines.push(decl.clone());
            define_files.push(file_idx);
        }

        for decl in &file.ast.file_sets {
            all_file_sets.push(decl.clone());
            file_set_files.push(file_idx);
        }

        for decl in &file.ast.patterns {
            all_patterns.push(decl.clone());
            pattern_files.push(file_idx);
        }
    }

    let origins = ErrorFiles {
        sources: &[],
        derives: &[],
        defines: &define_files,
        file_sets: &file_set_files,
        patterns: &pattern_files,
    };

    let defines = DefineEnv::compile(&all_defines).map_err(|err| located_error(files, &origins, &err))?;
    let file_sets = FileSetEnv::compile(&all_file_sets).map_err(|err| located_error(files, &origins, &err))?;
    let patterns = PatternEnv::compile(&all_patterns).map_err(|err| located_error(files, &origins, &err))?;

    Ok(GlobalEnvs {
        defines,
        file_sets,
        patterns,
        define_files,
        file_set_files,
        pattern_files,
    })
}

struct SourceLowering<'a> {
    file_sets: &'a FileSetEnv,
    defines: &'a DefineEnv,
    patterns: &'a PatternEnv,
    interner: &'a mut Interner,
    names: BTreeSet<String>,
    plans: Vec<SourcePlan>,
    source_files: Vec<usize>,
}

impl SourceLowering<'_> {
    fn lower_file(&mut self, file: &definitions::DefinitionFile, file_idx: usize) -> Result<(), Vec<String>> {
        let path = file.path.as_deref();

        for source in file.ast.all_sources() {
            if !self.names.insert(source.name.clone()) {
                return Err(definitions::error(
                    path,
                    "Duplicate source name",
                    Some(source.name_span),
                ));
            }

            let resolved = self
                .file_sets
                .resolve_source(source)
                .map_err(|err| definitions::error(path, &err.message, Some(err.span)))?;
            let resolved = self.patterns.expand_source(&resolved);

            let plan = lower_source_with_defines(&resolved, self.defines, self.interner)
                .map_err(|err| definitions::error(path, &err.message, Some(err.span)))?;

            self.plans.push(plan);
            self.source_files.push(file_idx);
        }

        Ok(())
    }
}

struct LoweredSources {
    plans: Vec<SourcePlan>,
    source_files: Vec<usize>,
}

fn lower_sources(
    files: &[definitions::DefinitionFile],
    file_sets: &FileSetEnv,
    defines: &DefineEnv,
    patterns: &PatternEnv,
    interner: &mut Interner,
) -> Result<LoweredSources, Vec<String>> {
    let mut lowering = SourceLowering {
        file_sets,
        defines,
        patterns,
        interner,
        names: BTreeSet::new(),
        plans: Vec::new(),
        source_files: Vec::new(),
    };

    for (file_idx, file) in files.iter().enumerate() {
        lowering.lower_file(file, file_idx)?;
    }

    Ok(LoweredSources {
        plans: lowering.plans,
        source_files: lowering.source_files,
    })
}

fn lower_derives_and_cross_plan(
    files: &[definitions::DefinitionFile],
    envs: &GlobalEnvs,
    sources: &LoweredSources,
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
        sources: &sources.source_files,
        derives: &derive_ast_files,
        defines: &envs.define_files,
        file_sets: &envs.file_set_files,
        patterns: &envs.pattern_files,
    };

    let (derives, derive_order) =
        lower_derived_rules_located_with_defines(&all_derives, &sources.plans, &envs.defines, interner)
            .map_err(|err| located_error(files, &derive_origins, &err))?;

    let derive_files: Vec<usize> = derive_order.into_iter().map(|idx| derive_ast_files[idx]).collect();
    let cross_origins = ErrorFiles {
        sources: &sources.source_files,
        derives: &derive_files,
        defines: &envs.define_files,
        file_sets: &envs.file_set_files,
        patterns: &envs.pattern_files,
    };

    let cross_plan = lower_cross_fact_plan_located(&sources.plans, &derives, interner)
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

struct CrossRuleEnv<'a> {
    plans: &'a [SourcePlan],
    derives: &'a [DerivedRule],
    defines: &'a DefineEnv,
}

fn lower_cross_rules(
    files: Vec<definitions::DefinitionFile>,
    env: &CrossRuleEnv<'_>,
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
            lower_join_rules_with_defines(&file.ast.join_rules, env.plans, env.derives, env.defines, interner)
                .map_err(|err| definitions::error(path, &err.message, Some(err.span)))?,
        );

        groups.extend(
            lower_group_rules_with_defines(&file.ast.group_rules, env.plans, env.derives, env.defines, interner)
                .map_err(|err| definitions::error(path, &err.message, Some(err.span)))?,
        );

        queries.extend(
            lower_query_rules_with_defines(&file.ast.query_rules, env.plans, env.derives, env.defines, interner)
                .map_err(|err| definitions::error(path, &err.message, Some(err.span)))?,
        );

        require_any.extend(
            lower_require_any_rules(&file.ast.require_any_rules, env.plans, env.derives, interner)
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
    patterns: &'a [usize],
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
        ErrorOrigin::Pattern(idx) => origins.patterns[idx],
    };

    definitions::error(
        files[file_idx].path.as_deref(),
        &err.error.message,
        Some(err.error.span),
    )
}
