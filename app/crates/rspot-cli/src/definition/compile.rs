// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Compilation and located-error formatting for loaded `.rspot` definition suites.
use std::collections::BTreeSet;
use std::path::Path;

use rspot_core::{
    DefineEnv, ErrorOrigin, FileSetEnv, Interner, LineMap, LocatedLowerError, Span, collect_define_expansions,
    lower_cross_fact_plan_located, lower_derived_rules_located_with_defines, lower_group_rules_with_defines,
    lower_join_rules_with_defines, lower_query_rules_with_defines, lower_require_any_rules, lower_source_with_defines,
};

use super::CompiledSuite;
use super::imports::DefinitionFile;

pub(super) fn compile_suite(files: &[DefinitionFile]) -> Result<CompiledSuite, String> {
    let mut all_define_asts = Vec::new();
    let mut define_files = Vec::new();
    let mut all_file_set_asts = Vec::new();
    let mut file_set_files = Vec::new();
    for (file_idx, file) in files.iter().enumerate() {
        for decl in &file.ast.defines {
            all_define_asts.push(decl.clone());
            define_files.push(file_idx);
        }
        for decl in &file.ast.file_sets {
            all_file_set_asts.push(decl.clone());
            file_set_files.push(file_idx);
        }
    }
    let defines = DefineEnv::compile(&all_define_asts).map_err(|err| {
        let origin_files = ErrorFiles {
            sources: &[],
            derives: &[],
            defines: &define_files,
            file_sets: &file_set_files,
        };
        format_located_error(files, &origin_files, &err)
    })?;
    let file_sets = FileSetEnv::compile(&all_file_set_asts).map_err(|err| {
        let origin_files = ErrorFiles {
            sources: &[],
            derives: &[],
            defines: &define_files,
            file_sets: &file_set_files,
        };
        format_located_error(files, &origin_files, &err)
    })?;

    let mut interner = Interner::new();
    let mut plans = Vec::new();
    let mut source_files = Vec::new();
    let mut names = BTreeSet::new();
    for (file_idx, file) in files.iter().enumerate() {
        for source in file.ast.all_sources() {
            if !names.insert(&source.name) {
                let message = format!("duplicate source '{}'", source.name);
                return Err(format_span_error(&file.path, &file.text, &message, source.name_span));
            }
            let resolved = file_sets
                .resolve_source(source)
                .map_err(|err| format_span_error(&file.path, &file.text, &err.message, err.span))?;
            let plan = lower_source_with_defines(&resolved, &defines, &mut interner)
                .map_err(|err| format_span_error(&file.path, &file.text, &err.message, err.span))?;
            plans.push(plan);
            source_files.push(file_idx);
        }
    }
    let mut all_derive_asts = Vec::new();
    let mut derive_ast_files = Vec::new();
    for (file_idx, file) in files.iter().enumerate() {
        for rule in &file.ast.derive_rules {
            all_derive_asts.push(rule.clone());
            derive_ast_files.push(file_idx);
        }
    }
    let (derives, derive_order) =
        lower_derived_rules_located_with_defines(&all_derive_asts, &plans, &defines, &interner).map_err(|err| {
            let origin_files = ErrorFiles {
                sources: &source_files,
                derives: &derive_ast_files,
                defines: &define_files,
                file_sets: &file_set_files,
            };
            format_located_error(files, &origin_files, &err)
        })?;
    let derive_files: Vec<usize> = derive_order.into_iter().map(|idx| derive_ast_files[idx]).collect();
    let cross_plan = lower_cross_fact_plan_located(&plans, &derives, &interner).map_err(|err| {
        let origin_files = ErrorFiles {
            sources: &source_files,
            derives: &derive_files,
            defines: &define_files,
            file_sets: &file_set_files,
        };
        format_located_error(files, &origin_files, &err)
    })?;
    let mut joins = Vec::new();
    let mut groups = Vec::new();
    let mut queries = Vec::new();
    let mut require_any = Vec::new();
    let mut all_sources = Vec::new();
    let mut all_joins = Vec::new();
    let mut all_groups = Vec::new();
    let mut all_queries = Vec::new();
    for file in files {
        all_sources.extend(file.ast.all_sources());
        all_joins.extend(file.ast.join_rules.iter().cloned());
        all_groups.extend(file.ast.group_rules.iter().cloned());
        all_queries.extend(file.ast.query_rules.iter().cloned());
        let rules = lower_join_rules_with_defines(&file.ast.join_rules, &plans, &derives, &defines, &mut interner)
            .map_err(|err| format_span_error(&file.path, &file.text, &err.message, err.span))?;
        joins.extend(rules);
        let group_rules =
            lower_group_rules_with_defines(&file.ast.group_rules, &plans, &derives, &defines, &mut interner)
                .map_err(|err| format_span_error(&file.path, &file.text, &err.message, err.span))?;
        groups.extend(group_rules);
        let query_rules =
            lower_query_rules_with_defines(&file.ast.query_rules, &plans, &derives, &defines, &mut interner)
                .map_err(|err| format_span_error(&file.path, &file.text, &err.message, err.span))?;
        queries.extend(query_rules);
        let req_rules = lower_require_any_rules(&file.ast.require_any_rules, &plans, &derives, &mut interner)
            .map_err(|err| format_span_error(&file.path, &file.text, &err.message, err.span))?;
        require_any.extend(req_rules);
    }
    let expansions = collect_define_expansions(
        &all_sources,
        &all_derive_asts,
        &all_joins,
        &all_groups,
        &all_queries,
        &defines,
    );
    Ok(CompiledSuite {
        defines: defines.defs().to_vec(),
        file_sets: file_sets.sets().to_vec(),
        expansions,
        plans,
        derives,
        cross_plan,
        joins,
        groups,
        queries,
        require_any,
        interner,
    })
}

struct ErrorFiles<'a> {
    sources: &'a [usize],
    derives: &'a [usize],
    defines: &'a [usize],
    file_sets: &'a [usize],
}

fn format_located_error(files: &[DefinitionFile], origins: &ErrorFiles<'_>, err: &LocatedLowerError) -> String {
    let file_idx = match err.origin {
        ErrorOrigin::Source(idx) => origins.sources[idx],
        ErrorOrigin::Derive(idx) => origins.derives[idx],
        ErrorOrigin::Define(idx) => origins.defines[idx],
        ErrorOrigin::FileSet(idx) => origins.file_sets[idx],
    };
    let file = &files[file_idx];
    format_span_error(&file.path, &file.text, &err.error.message, err.error.span)
}

pub(super) fn format_span_error(path: &Path, source: &str, message: &str, span: Span) -> String {
    let pos = LineMap::new(source).position(source, span.start);

    format!("{}@{}:{} - {message}.", path.display(), pos.line, pos.column)
}
