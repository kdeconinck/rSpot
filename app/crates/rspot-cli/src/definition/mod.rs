// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Shared `.rspot` definition loader with `path@line:col` error formatting.
mod compile;
mod imports;
#[cfg(test)]
mod tests;

use std::fmt::Write;
use std::path::{Path, PathBuf};

use rspot_core::{
    CompiledDefine, CompiledFileSet, CrossEvalPlan, DefineExpansion, DefinitionAst, DerivedRule, GroupRule, Interner,
    JoinRule, QueryRule, RequireAnyRule, SourcePlan,
};

use compile::{compile_suite, format_span_error};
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
    /// Validated top-level `pattern` declarations shared across all imported files.
    pub patterns: Vec<rspot_core::PatternDeclAst>,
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
        patterns: Vec::new(),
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
        extend_definition(&mut ast, &file.ast);
    }

    ast
}

fn extend_definition(ast: &mut DefinitionAst, local: &DefinitionAst) {
    for source in local.source.iter().chain(local.extra_sources.iter()) {
        if ast.source.is_none() {
            ast.source = Some(source.clone());
        } else {
            ast.extra_sources.push(source.clone());
        }
    }

    ast.derive_rules.extend(local.derive_rules.iter().cloned());
    ast.defines.extend(local.defines.iter().cloned());
    ast.file_sets.extend(local.file_sets.iter().cloned());
    ast.patterns.extend(local.patterns.iter().cloned());
    ast.join_rules.extend(local.join_rules.iter().cloned());
    ast.group_rules.extend(local.group_rules.iter().cloned());
    ast.query_rules.extend(local.query_rules.iter().cloned());
    ast.require_any_rules.extend(local.require_any_rules.iter().cloned());
    ast.tests.extend(local.tests.iter().cloned());
    ast.multi_tests.extend(local.multi_tests.iter().cloned());
}
