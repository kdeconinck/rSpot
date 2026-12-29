// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Shared `.rspot` definition loader with `path@line:col` error formatting.

mod imports;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::fmt::Write;
use std::path::{Path, PathBuf};

use rspot_core::{
    CompiledDefine, CompiledFileSet, CrossEvalPlan, DefineEnv, DefineExpansion, DefinitionAst, DerivedRule,
    ErrorOrigin, FileSetEnv, GroupRule, Interner, JoinRule, LineMap, LocatedLowerError, QueryRule, RequireAnyRule,
    SourcePlan, Span, collect_define_expansions, lower_cross_fact_plan_located,
    lower_derived_rules_located_with_defines, lower_group_rules_with_defines, lower_join_rules_with_defines,
    lower_query_rules_with_defines, lower_require_any_rules, lower_source_with_defines,
};

use imports::{DefinitionFile, load_files};

/// Loaded import record describing one definition file and the paths it imports.
pub struct ImportRecord {
    /// Filesystem path of the loaded definition file.
    pub path: String,
    /// Raw import paths declared inside this file, in declaration order.
    pub imports: Vec<String>,
}

/// Original text and parsed AST retained for one loaded definition file.
pub struct DefinitionOriginFile {
    /// Filesystem path of the loaded definition file.
    pub path: PathBuf,
    /// Unmodified file contents.
    pub text: String,
    /// Parsed AST whose spans remain local to `text`.
    pub ast: DefinitionAst,
}

/// Parsed definition AST paired with its compiled multi-source [`CompiledSuite`].
pub struct LoadedDefinition {
    /// Length-delimited paths and contents of every definition file, used to invalidate cached analysis results.
    pub text: String,
    /// Merged definition AST including imported inline tests; spans remain local to the originating files.
    pub ast: DefinitionAst,
    /// Loaded definition files in dependency-first evaluation order.
    pub imports: Vec<ImportRecord>,
    /// Original definition files in dependency-first order for per-rule playground exports.
    pub origin_files: Vec<DefinitionOriginFile>,
    /// Compiled plans for every `source` block and top-level join rule.
    pub suite: CompiledSuite,
}

/// Multi-source compiled plans and join rules sharing a single [`Interner`].
pub struct CompiledSuite {
    /// Validated `define` declarations shared across all imported files.
    pub defines: Vec<CompiledDefine>,
    /// Validated `files` declarations shared across all imported files.
    pub file_sets: Vec<CompiledFileSet>,
    /// Recorded call expansions for `rspot plan`.
    pub expansions: Vec<DefineExpansion>,
    /// Lowered plans for every `source` block in declaration order.
    pub plans: Vec<SourcePlan>,
    /// Lowered top-level `derive` join rules in topological order.
    pub derives: Vec<DerivedRule>,
    /// Unified topological plan for deferred cross-fact computed fields and `derive` rules.
    pub cross_plan: CrossEvalPlan,
    /// Lowered top-level cross-file and cross-source join rules.
    pub joins: Vec<JoinRule>,
    /// Lowered top-level cross-file and cross-source group aggregation rules.
    pub groups: Vec<GroupRule>,
    /// Lowered top-level `for each` query rules over extracted and derived facts.
    pub queries: Vec<QueryRule>,
    /// Lowered top-level `require any <Source>.<Fact>` rules.
    pub require_any: Vec<RequireAnyRule>,
    /// Owning symbol interner shared across all plans and joins.
    pub interner: Interner,
}

impl CompiledSuite {
    /// Returns the compiled plans matching `path`, falling back to filename matching
    /// and then the sole plan when only one source block is declared.
    pub fn matching_plans(&self, path: &str) -> Vec<&SourcePlan> {
        let matched: Vec<&SourcePlan> = self.plans.iter().filter(|plan| plan.matches_path(path)).collect();

        if !matched.is_empty() {
            return matched;
        }

        if let Some(name) = Path::new(path).file_name().and_then(|name| name.to_str()) {
            let by_name: Vec<&SourcePlan> = self.plans.iter().filter(|plan| plan.matches_path(name)).collect();

            if !by_name.is_empty() {
                return by_name;
            }
        }

        if self.plans.len() == 1 {
            return vec![&self.plans[0]];
        }

        Vec::new()
    }
}

/// Resolves imports and compiles a suite, formatting errors against their originating files.
pub fn load_definition(path: &Path) -> Result<LoadedDefinition, String> {
    let files = load_files(path)?;
    let suite = compile_suite(&files)?;
    let text = cache_identity(&files);
    let imports = files
        .iter()
        .map(|file| ImportRecord {
            path: file.path.to_string_lossy().replace('\\', "/"),
            imports: file.ast.imports.iter().map(|entry| entry.value.clone()).collect(),
        })
        .collect();
    let ast = merge_definitions(&files);
    let origin_files = files
        .into_iter()
        .map(|file| DefinitionOriginFile {
            path: file.path,
            text: file.text,
            ast: file.ast,
        })
        .collect();
    Ok(LoadedDefinition {
        text,
        ast,
        imports,
        origin_files,
        suite,
    })
}

fn compile_suite(files: &[DefinitionFile]) -> Result<CompiledSuite, String> {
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

fn cache_identity(files: &[DefinitionFile]) -> String {
    let mut identity = String::new();
    for file in files {
        let path = file.path.to_string_lossy();
        write!(identity, "{}:{path}{}:{}", path.len(), file.text.len(), file.text).unwrap();
    }
    identity
}

fn merge_definitions(files: &[DefinitionFile]) -> DefinitionAst {
    let mut ast = DefinitionAst {
        imports: Vec::new(),
        defines: Vec::new(),
        file_sets: Vec::new(),
        source: None,
        extra_sources: Vec::new(),
        derive_rules: Vec::new(),
        join_rules: Vec::new(),
        group_rules: Vec::new(),
        query_rules: Vec::new(),
        require_any_rules: Vec::new(),
        tests: Vec::new(),
        multi_tests: Vec::new(),
    };
    for file in files {
        let local = &file.ast;
        for source in local.source.iter().chain(local.extra_sources.iter()) {
            let source = source.clone();
            if ast.source.is_none() {
                ast.source = Some(source);
            } else {
                ast.extra_sources.push(source);
            }
        }
        ast.derive_rules.extend(local.derive_rules.iter().cloned());
        ast.defines.extend(local.defines.iter().cloned());
        ast.file_sets.extend(local.file_sets.iter().cloned());
        ast.join_rules.extend(local.join_rules.iter().cloned());
        ast.group_rules.extend(local.group_rules.iter().cloned());
        ast.query_rules.extend(local.query_rules.iter().cloned());
        ast.require_any_rules.extend(local.require_any_rules.iter().cloned());
        ast.tests.extend(local.tests.iter().cloned());
        ast.multi_tests.extend(local.multi_tests.iter().cloned());
    }
    ast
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

fn format_span_error(path: &Path, source: &str, message: &str, span: Span) -> String {
    let pos = LineMap::new(source).position(source, span.start);

    format!("{}@{}:{} - {message}.", path.display(), pos.line, pos.column)
}
