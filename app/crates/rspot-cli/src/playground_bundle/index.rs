// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Dependency index and transitive closure resolution for playground bundle definitions.
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use rspot_core::{JoinExemption, WhereExpr};

use super::refs::{collect_expr_sources, collect_file_defines, collect_file_source_refs};
use crate::definition::{CompiledSuite, DefinitionOriginFile};

pub(super) struct OriginIndex {
    pub(super) canonical_paths: Vec<PathBuf>,
    path_to_idx: BTreeMap<PathBuf, usize>,
    source_files: BTreeMap<String, usize>,
    define_files: BTreeMap<String, usize>,
    file_set_files: BTreeMap<String, usize>,
    derive_files: BTreeMap<(String, String), usize>,
    rule_files: BTreeMap<String, usize>,
}

impl OriginIndex {
    pub(super) fn new(files: &[DefinitionOriginFile]) -> Self {
        let mut canonical_paths = Vec::with_capacity(files.len());
        let mut path_to_idx = BTreeMap::new();
        let mut source_files = BTreeMap::new();
        let mut define_files = BTreeMap::new();
        let mut file_set_files = BTreeMap::new();
        let mut derive_files = BTreeMap::new();
        let mut rule_files = BTreeMap::new();

        for (idx, file) in files.iter().enumerate() {
            let canonical = fs::canonicalize(&file.path).unwrap_or_else(|_| file.path.clone());
            path_to_idx.insert(canonical.clone(), idx);
            canonical_paths.push(canonical);

            for decl in &file.ast.defines {
                define_files.insert(decl.name.clone(), idx);
            }
            for decl in &file.ast.file_sets {
                file_set_files.insert(decl.name.clone(), idx);
            }
            for src in file.ast.all_sources() {
                source_files.insert(src.name.clone(), idx);
                for rule in &src.rules {
                    rule_files.insert(rule.id.clone(), idx);
                }
                for rule in &src.fact_rules {
                    rule_files.insert(rule.id.clone(), idx);
                }
                for rule in &src.unique_rules {
                    rule_files.insert(rule.id.clone(), idx);
                }
            }
            for derive in &file.ast.derive_rules {
                derive_files.insert(
                    (derive.output.source_name.clone(), derive.output.fact_name.clone()),
                    idx,
                );
            }
            for rule in &file.ast.join_rules {
                rule_files.insert(rule.id.clone(), idx);
            }
            for rule in &file.ast.group_rules {
                rule_files.insert(rule.id.clone(), idx);
            }
            for rule in &file.ast.query_rules {
                rule_files.insert(rule.id.clone(), idx);
            }
            for rule in &file.ast.require_any_rules {
                rule_files.insert(rule.id.clone(), idx);
            }
        }

        Self {
            canonical_paths,
            path_to_idx,
            source_files,
            define_files,
            file_set_files,
            derive_files,
            rule_files,
        }
    }

    pub(super) fn resolve_import(&self, importer: &DefinitionOriginFile, raw_import: &str) -> Option<usize> {
        let joined = importer
            .path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(raw_import);
        let canonical = fs::canonicalize(&joined).unwrap_or(joined);
        self.path_to_idx.get(&canonical).copied()
    }
}

pub(super) struct RuleTarget {
    pub(super) owner_file: usize,
    pub(super) initial_sources: BTreeSet<String>,
    pub(super) cross_file: bool,
}

pub(super) fn find_rule_target(rule_name: &str, suite: &CompiledSuite, index: &OriginIndex) -> Option<RuleTarget> {
    let &owner_file = index.rule_files.get(rule_name)?;
    find_plan_rule_target(rule_name, suite, owner_file).or_else(|| find_cross_rule_target(rule_name, suite, owner_file))
}

fn find_plan_rule_target(rule_name: &str, suite: &CompiledSuite, owner_file: usize) -> Option<RuleTarget> {
    for plan in &suite.plans {
        let plan_name = suite.interner.resolve(plan.name).to_string();
        if let Some(rule) = plan.rules.iter().find(|r| suite.interner.resolve(r.id) == rule_name) {
            return Some(local_filter_target(owner_file, plan_name, rule.filter.as_ref()));
        }
        if let Some(rule) = plan
            .fact_rules
            .iter()
            .find(|r| suite.interner.resolve(r.id) == rule_name)
        {
            return Some(local_filter_target(owner_file, plan_name, rule.filter.as_ref()));
        }
        if plan
            .unique_rules
            .iter()
            .any(|r| suite.interner.resolve(r.id) == rule_name)
        {
            return Some(RuleTarget {
                owner_file,
                initial_sources: BTreeSet::from([plan_name]),
                cross_file: true,
            });
        }
    }

    None
}

fn local_filter_target(owner_file: usize, plan_name: String, filter: Option<&WhereExpr>) -> RuleTarget {
    let mut initial_sources = BTreeSet::from([plan_name]);
    let mut cross_file = false;
    if let Some(expr) = filter {
        let mut refs = BTreeSet::new();
        collect_expr_sources(expr, &mut refs);
        if !refs.is_empty() {
            cross_file = true;
            initial_sources.extend(refs);
        }
    }

    RuleTarget {
        owner_file,
        initial_sources,
        cross_file,
    }
}

fn find_cross_rule_target(rule_name: &str, suite: &CompiledSuite, owner_file: usize) -> Option<RuleTarget> {
    let mut initial_sources = BTreeSet::new();

    if let Some(rule) = suite.joins.iter().find(|r| suite.interner.resolve(r.id) == rule_name) {
        initial_sources.insert(rule.left_source.clone());
        initial_sources.insert(rule.right_source.clone());
        for exemption in &rule.exemptions {
            match exemption {
                JoinExemption::Related { source, .. } => {
                    initial_sources.insert(source.clone());
                }
                JoinExemption::Condition(expr) => collect_expr_sources(expr, &mut initial_sources),
            }
        }
        return Some(cross_target(owner_file, initial_sources));
    }

    if let Some(rule) = suite.groups.iter().find(|r| suite.interner.resolve(r.id) == rule_name) {
        initial_sources.insert(rule.target_source.clone());
        initial_sources.extend(rule.counts.iter().map(|count| count.source.clone()));
        collect_expr_sources(&rule.filter, &mut initial_sources);
        return Some(cross_target(owner_file, initial_sources));
    }

    if let Some(rule) = suite.queries.iter().find(|r| suite.interner.resolve(r.id) == rule_name) {
        initial_sources.insert(rule.source.clone());
        if let Some(filter) = &rule.filter {
            collect_expr_sources(filter, &mut initial_sources);
        }
        return Some(cross_target(owner_file, initial_sources));
    }

    let rule = suite
        .require_any
        .iter()
        .find(|r| suite.interner.resolve(r.id) == rule_name)?;
    initial_sources.insert(rule.source.clone());
    Some(cross_target(owner_file, initial_sources))
}

fn cross_target(owner_file: usize, initial_sources: BTreeSet<String>) -> RuleTarget {
    RuleTarget {
        owner_file,
        initial_sources,
        cross_file: true,
    }
}

pub(super) fn expand_eval_sources(target: &RuleTarget, suite: &CompiledSuite) -> BTreeSet<String> {
    let mut sources = target.initial_sources.clone();
    let mut changed = true;
    while changed {
        changed = false;
        for plan in &suite.plans {
            let name = suite.interner.resolve(plan.name);
            if !sources.contains(name) {
                continue;
            }
            for fact in &plan.facts {
                for field in &fact.computed {
                    let mut refs = BTreeSet::new();
                    collect_expr_sources(&field.expr, &mut refs);
                    for r in refs {
                        changed |= sources.insert(r);
                    }
                }
            }
        }
        for derive in &suite.derives {
            if !sources.contains(&derive.output_source) {
                continue;
            }
            changed |= sources.insert(derive.left_source.clone());
            changed |= sources.insert(derive.right_source.clone());
            for (src, _) in &derive.unions {
                changed |= sources.insert(src.clone());
            }
            if let Some(filter) = &derive.filter {
                let mut refs = BTreeSet::new();
                collect_expr_sources(filter, &mut refs);
                for r in refs {
                    changed |= sources.insert(r);
                }
            }
            for field in &derive.computed {
                let mut refs = BTreeSet::new();
                collect_expr_sources(&field.expr, &mut refs);
                for r in refs {
                    changed |= sources.insert(r);
                }
            }
        }
    }
    sources
}

pub(super) fn expand_definition_files(
    target: &RuleTarget,
    eval_sources: &BTreeSet<String>,
    files: &[DefinitionOriginFile],
    index: &OriginIndex,
) -> BTreeSet<usize> {
    let mut needed = BTreeSet::new();
    needed.insert(target.owner_file);
    for src in eval_sources {
        if let Some(&idx) = index.source_files.get(src) {
            needed.insert(idx);
        }
    }
    for ((out_src, _), &idx) in &index.derive_files {
        if eval_sources.contains(out_src) {
            needed.insert(idx);
        }
    }

    // Expand transitively so every declaration referenced anywhere inside included files compiles.
    let mut queue: Vec<usize> = needed.iter().copied().collect();
    while let Some(file_idx) = queue.pop() {
        let ast = &files[file_idx].ast;
        let mut add = |maybe_idx: Option<usize>| {
            if let Some(idx) = maybe_idx
                && needed.insert(idx)
            {
                queue.push(idx);
            }
        };

        for src in ast.all_sources() {
            if let Some(fs_ref) = &src.file_set {
                add(index.file_set_files.get(&fs_ref.value).copied());
            }
        }
        let mut defines = BTreeSet::new();
        collect_file_defines(ast, &mut defines);
        for name in defines {
            add(index.define_files.get(&name).copied());
        }
        let mut src_refs = BTreeSet::new();
        collect_file_source_refs(ast, &mut src_refs);
        for src_name in src_refs {
            add(index.source_files.get(&src_name).copied());
            for ((out_src, _), &idx) in &index.derive_files {
                if out_src == &src_name {
                    add(Some(idx));
                }
            }
        }
    }
    needed
}
