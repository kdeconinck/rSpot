// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Compilation and located-error formatting for loaded `.rspot` definition suites.
use std::collections::BTreeSet;
use std::path::Path;

use rspot_core::{
    DefineEnv, ErrorOrigin, FileSetEnv, Interner, LineMap, LocatedLowerError, PatternEnv, Span,
    collect_define_expansions, lower_cross_fact_plan_located, lower_derived_rules_located_with_defines,
    lower_group_rules_with_defines, lower_join_rules_with_defines, lower_query_rules_with_defines,
    lower_require_any_rules, lower_source_with_defines,
};

use super::CompiledSuite;
use super::imports::DefinitionFile;

pub(super) fn compile_suite(files: &[DefinitionFile]) -> Result<CompiledSuite, String> {
    let envs = compile_global_envs(files)?;
    let mut interner = Interner::new();
    let (plans, source_files) = lower_all_sources(files, &envs, &mut interner)?;
    let (derives, cross_plan, all_derive_asts) =
        lower_derives_and_cross(files, &envs, &plans, &source_files, &interner)?;
    let cross = lower_cross_rules(files, &plans, &derives, &envs.defines, &mut interner)?;
    let expansions = collect_suite_expansions(files, &all_derive_asts, &envs.defines);

    Ok(CompiledSuite {
        defines: envs.defines.defs().to_vec(),
        file_sets: envs.file_sets.sets().to_vec(),
        patterns: envs.patterns.decls().to_vec(),
        expansions,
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

struct GlobalEnvs {
    defines: DefineEnv,
    file_sets: FileSetEnv,
    patterns: PatternEnv,
    define_files: Vec<usize>,
    file_set_files: Vec<usize>,
    pattern_files: Vec<usize>,
}

fn compile_global_envs(files: &[DefinitionFile]) -> Result<GlobalEnvs, String> {
    let mut all_define_asts = Vec::new();
    let mut define_files = Vec::new();
    let mut all_file_set_asts = Vec::new();
    let mut file_set_files = Vec::new();
    let mut all_pattern_asts = Vec::new();
    let mut pattern_files = Vec::new();

    for (file_idx, file) in files.iter().enumerate() {
        for decl in &file.ast.defines {
            all_define_asts.push(decl.clone());
            define_files.push(file_idx);
        }

        for decl in &file.ast.file_sets {
            all_file_set_asts.push(decl.clone());
            file_set_files.push(file_idx);
        }

        for decl in &file.ast.patterns {
            all_pattern_asts.push(decl.clone());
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

    let defines = DefineEnv::compile(&all_define_asts).map_err(|err| format_located_error(files, &origins, &err))?;
    let file_sets =
        FileSetEnv::compile(&all_file_set_asts).map_err(|err| format_located_error(files, &origins, &err))?;
    let patterns =
        PatternEnv::compile(&all_pattern_asts).map_err(|err| format_located_error(files, &origins, &err))?;

    Ok(GlobalEnvs {
        defines,
        file_sets,
        patterns,
        define_files,
        file_set_files,
        pattern_files,
    })
}

fn lower_all_sources(
    files: &[DefinitionFile],
    envs: &GlobalEnvs,
    interner: &mut Interner,
) -> Result<(Vec<rspot_core::SourcePlan>, Vec<usize>), String> {
    let mut plans = Vec::new();
    let mut source_files = Vec::new();
    let mut names = BTreeSet::new();

    for (file_idx, file) in files.iter().enumerate() {
        lower_file_sources(
            file,
            file_idx,
            envs,
            interner,
            &mut names,
            &mut plans,
            &mut source_files,
        )?;
    }

    Ok((plans, source_files))
}

fn lower_file_sources<'a>(
    file: &'a DefinitionFile,
    file_idx: usize,
    envs: &GlobalEnvs,
    interner: &mut Interner,
    names: &mut BTreeSet<&'a str>,
    plans: &mut Vec<rspot_core::SourcePlan>,
    source_files: &mut Vec<usize>,
) -> Result<(), String> {
    for source in file.ast.all_sources() {
        if !names.insert(source.name.as_str()) {
            let message = format!("duplicate source '{}'", source.name);

            return Err(format_span_error(&file.path, &file.text, &message, source.name_span));
        }

        let resolved = envs
            .file_sets
            .resolve_source(source)
            .map_err(|err| format_span_error(&file.path, &file.text, &err.message, err.span))?;
        let resolved = envs.patterns.expand_source(&resolved);

        let plan = lower_source_with_defines(&resolved, &envs.defines, interner)
            .map_err(|err| format_span_error(&file.path, &file.text, &err.message, err.span))?;

        plans.push(plan);
        source_files.push(file_idx);
    }

    Ok(())
}

fn lower_derives_and_cross(
    files: &[DefinitionFile],
    envs: &GlobalEnvs,
    plans: &[rspot_core::SourcePlan],
    source_files: &[usize],
    interner: &Interner,
) -> Result<
    (
        Vec<rspot_core::DerivedRule>,
        rspot_core::CrossEvalPlan,
        Vec<rspot_core::DeriveRuleAst>,
    ),
    String,
> {
    let mut all_derive_asts = Vec::new();
    let mut derive_ast_files = Vec::new();

    for (file_idx, file) in files.iter().enumerate() {
        for rule in &file.ast.derive_rules {
            all_derive_asts.push(rule.clone());
            derive_ast_files.push(file_idx);
        }
    }

    let derive_origins = ErrorFiles {
        sources: source_files,
        derives: &derive_ast_files,
        defines: &envs.define_files,
        file_sets: &envs.file_set_files,
        patterns: &envs.pattern_files,
    };

    let (derives, derive_order) =
        lower_derived_rules_located_with_defines(&all_derive_asts, plans, &envs.defines, interner)
            .map_err(|err| format_located_error(files, &derive_origins, &err))?;

    let derive_files: Vec<usize> = derive_order.into_iter().map(|idx| derive_ast_files[idx]).collect();
    let cross_origins = ErrorFiles {
        sources: source_files,
        derives: &derive_files,
        defines: &envs.define_files,
        file_sets: &envs.file_set_files,
        patterns: &envs.pattern_files,
    };

    let cross_plan = lower_cross_fact_plan_located(plans, &derives, interner)
        .map_err(|err| format_located_error(files, &cross_origins, &err))?;

    Ok((derives, cross_plan, all_derive_asts))
}

struct LoweredCrossRules {
    joins: Vec<rspot_core::JoinRule>,
    groups: Vec<rspot_core::GroupRule>,
    queries: Vec<rspot_core::QueryRule>,
    require_any: Vec<rspot_core::RequireAnyRule>,
}

fn lower_cross_rules(
    files: &[DefinitionFile],
    plans: &[rspot_core::SourcePlan],
    derives: &[rspot_core::DerivedRule],
    defines: &DefineEnv,
    interner: &mut Interner,
) -> Result<LoweredCrossRules, String> {
    let mut joins = Vec::new();
    let mut groups = Vec::new();
    let mut queries = Vec::new();
    let mut require_any = Vec::new();

    for file in files {
        let on_err = |err: rspot_core::LowerError| format_span_error(&file.path, &file.text, &err.message, err.span);

        joins.extend(
            lower_join_rules_with_defines(&file.ast.join_rules, plans, derives, defines, interner).map_err(on_err)?,
        );

        groups.extend(
            lower_group_rules_with_defines(&file.ast.group_rules, plans, derives, defines, interner).map_err(on_err)?,
        );

        queries.extend(
            lower_query_rules_with_defines(&file.ast.query_rules, plans, derives, defines, interner).map_err(on_err)?,
        );

        require_any
            .extend(lower_require_any_rules(&file.ast.require_any_rules, plans, derives, interner).map_err(on_err)?);
    }

    Ok(LoweredCrossRules {
        joins,
        groups,
        queries,
        require_any,
    })
}

fn collect_suite_expansions(
    files: &[DefinitionFile],
    all_derive_asts: &[rspot_core::DeriveRuleAst],
    defines: &DefineEnv,
) -> Vec<rspot_core::DefineExpansion> {
    let mut all_sources = Vec::new();
    let mut all_joins = Vec::new();
    let mut all_groups = Vec::new();
    let mut all_queries = Vec::new();

    for file in files {
        all_sources.extend(file.ast.all_sources());
        all_joins.extend(file.ast.join_rules.iter().cloned());
        all_groups.extend(file.ast.group_rules.iter().cloned());
        all_queries.extend(file.ast.query_rules.iter().cloned());
    }

    collect_define_expansions(
        &all_sources,
        all_derive_asts,
        &all_joins,
        &all_groups,
        &all_queries,
        defines,
    )
}

struct ErrorFiles<'a> {
    sources: &'a [usize],
    derives: &'a [usize],
    defines: &'a [usize],
    file_sets: &'a [usize],
    patterns: &'a [usize],
}

fn format_located_error(files: &[DefinitionFile], origins: &ErrorFiles<'_>, err: &LocatedLowerError) -> String {
    let file_idx = match err.origin {
        ErrorOrigin::Source(idx) => origins.sources[idx],
        ErrorOrigin::Derive(idx) => origins.derives[idx],
        ErrorOrigin::Define(idx) => origins.defines[idx],
        ErrorOrigin::FileSet(idx) => origins.file_sets[idx],
        ErrorOrigin::Pattern(idx) => origins.patterns[idx],
    };

    let file = &files[file_idx];

    format_span_error(&file.path, &file.text, &err.error.message, err.error.span)
}

pub(super) fn format_span_error(path: &Path, source: &str, message: &str, span: Span) -> String {
    let pos = LineMap::new(source).position(source, span.start);

    format!("{}@{}:{} - {message}.", path.display(), pos.line, pos.column)
}
