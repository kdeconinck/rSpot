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
        let mut index = Self {
            canonical_paths: Vec::with_capacity(files.len()),
            path_to_idx: BTreeMap::new(),
            source_files: BTreeMap::new(),
            define_files: BTreeMap::new(),
            file_set_files: BTreeMap::new(),
            derive_files: BTreeMap::new(),
            rule_files: BTreeMap::new(),
        };

        for (idx, file) in files.iter().enumerate() {
            index.register_file(idx, file);
        }

        index
    }

    fn register_file(&mut self, idx: usize, file: &DefinitionOriginFile) {
        let canonical = fs::canonicalize(&file.path).unwrap_or_else(|_| file.path.clone());

        self.path_to_idx.insert(canonical.clone(), idx);
        self.canonical_paths.push(canonical);

        for decl in &file.ast.defines {
            self.define_files.insert(decl.name.clone(), idx);
        }

        for decl in &file.ast.file_sets {
            self.file_set_files.insert(decl.name.clone(), idx);
        }

        for src in file.ast.all_sources() {
            self.register_source(idx, src);
        }

        for derive in &file.ast.derive_rules {
            self.derive_files.insert(
                (derive.output.source_name.clone(), derive.output.fact_name.clone()),
                idx,
            );
        }

        self.register_cross_rules(idx, &file.ast);
    }

    fn register_source(&mut self, idx: usize, src: &rspot_core::SourceAst) {
        self.source_files.insert(src.name.clone(), idx);

        for rule in &src.rules {
            self.rule_files.insert(rule.id.clone(), idx);
        }

        for rule in &src.fact_rules {
            self.rule_files.insert(rule.id.clone(), idx);
        }

        for rule in &src.unique_rules {
            self.rule_files.insert(rule.id.clone(), idx);
        }
    }

    fn register_cross_rules(&mut self, idx: usize, ast: &rspot_core::DefinitionAst) {
        for rule in &ast.join_rules {
            self.rule_files.insert(rule.id.clone(), idx);
        }

        for rule in &ast.group_rules {
            self.rule_files.insert(rule.id.clone(), idx);
        }

        for rule in &ast.query_rules {
            self.rule_files.insert(rule.id.clone(), idx);
        }

        for rule in &ast.require_any_rules {
            self.rule_files.insert(rule.id.clone(), idx);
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
    suite
        .plans
        .iter()
        .find_map(|plan| find_rule_in_plan(plan, rule_name, &suite.interner, owner_file))
}

fn find_rule_in_plan(
    plan: &rspot_core::SourcePlan,
    rule_name: &str,
    interner: &rspot_core::Interner,
    owner_file: usize,
) -> Option<RuleTarget> {
    let plan_name = interner.resolve(plan.name).to_string();

    if let Some(rule) = plan.rules.iter().find(|r| interner.resolve(r.id) == rule_name) {
        return Some(local_filter_target(owner_file, plan_name, rule.filter.as_ref()));
    }

    if let Some(rule) = plan.fact_rules.iter().find(|r| interner.resolve(r.id) == rule_name) {
        return Some(local_filter_target(owner_file, plan_name, rule.filter.as_ref()));
    }

    if plan.unique_rules.iter().any(|r| interner.resolve(r.id) == rule_name) {
        return Some(RuleTarget {
            owner_file,
            initial_sources: BTreeSet::from([plan_name]),
            cross_file: true,
        });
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
    if let Some(rule) = suite.joins.iter().find(|r| suite.interner.resolve(r.id) == rule_name) {
        return Some(join_rule_target(rule, owner_file));
    }

    let mut initial_sources = BTreeSet::new();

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

fn join_rule_target(rule: &rspot_core::JoinRule, owner_file: usize) -> RuleTarget {
    let mut initial_sources = BTreeSet::from([rule.left_source.clone(), rule.right_source.clone()]);

    for exemption in &rule.exemptions {
        match exemption {
            JoinExemption::Related { source, .. } => {
                initial_sources.insert(source.clone());
            }
            JoinExemption::Condition(expr) => collect_expr_sources(expr, &mut initial_sources),
        }
    }

    cross_target(owner_file, initial_sources)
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

    while expand_eval_sources_step(suite, &mut sources) {}

    sources
}

fn expand_eval_sources_step(suite: &CompiledSuite, sources: &mut BTreeSet<String>) -> bool {
    let mut changed = false;

    for plan in &suite.plans {
        if sources.contains(suite.interner.resolve(plan.name)) {
            changed |= expand_plan_fact_sources(plan, sources);
        }
    }

    for derive in &suite.derives {
        if sources.contains(&derive.output_source) {
            changed |= expand_derive_sources(derive, sources);
        }
    }

    changed
}

fn expand_plan_fact_sources(plan: &rspot_core::SourcePlan, sources: &mut BTreeSet<String>) -> bool {
    let mut changed = false;

    for fact in &plan.facts {
        for field in &fact.computed {
            changed |= insert_expr_sources(&field.expr, sources);
        }
    }

    changed
}

fn expand_derive_sources(derive: &rspot_core::DerivedRule, sources: &mut BTreeSet<String>) -> bool {
    let mut changed = sources.insert(derive.left_source.clone());

    changed |= sources.insert(derive.right_source.clone());

    for (src, _) in &derive.unions {
        changed |= sources.insert(src.clone());
    }

    if let Some(filter) = &derive.filter {
        changed |= insert_expr_sources(filter, sources);
    }

    for field in &derive.computed {
        changed |= insert_expr_sources(&field.expr, sources);
    }

    changed
}

fn insert_expr_sources(expr: &WhereExpr, sources: &mut BTreeSet<String>) -> bool {
    let mut refs = BTreeSet::new();

    collect_expr_sources(expr, &mut refs);
    let mut changed = false;

    for name in refs {
        changed |= sources.insert(name);
    }

    changed
}

pub(super) fn expand_definition_files(
    target: &RuleTarget,
    eval_sources: &BTreeSet<String>,
    files: &[DefinitionOriginFile],
    index: &OriginIndex,
) -> BTreeSet<usize> {
    let mut needed = seed_needed_files(target, eval_sources, index);
    // Expand transitively so every declaration referenced anywhere inside included files compiles.
    let mut queue: Vec<usize> = needed.iter().copied().collect();

    while let Some(file_idx) = queue.pop() {
        enqueue_file_deps(&files[file_idx].ast, index, &mut needed, &mut queue);
    }

    needed
}

fn seed_needed_files(target: &RuleTarget, eval_sources: &BTreeSet<String>, index: &OriginIndex) -> BTreeSet<usize> {
    let mut needed = BTreeSet::from([target.owner_file]);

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

    needed
}

fn enqueue_file_deps(
    ast: &rspot_core::DefinitionAst,
    index: &OriginIndex,
    needed: &mut BTreeSet<usize>,
    queue: &mut Vec<usize>,
) {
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
        enqueue_derive_files(&src_name, index, &mut add);
    }
}

fn enqueue_derive_files(src_name: &str, index: &OriginIndex, add: &mut impl FnMut(Option<usize>)) {
    for ((out_src, _), &idx) in &index.derive_files {
        if out_src == src_name {
            add(Some(idx));
        }
    }
}
