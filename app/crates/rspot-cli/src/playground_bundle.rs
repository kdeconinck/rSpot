// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Builds minimal per-rule playground bundles preserving the relevant rule folder structure.
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use rspot_core::{DefinitionAst, Diagnostic, ExprAst, JoinExemption, JoinExemptionAst, SourceTable, WhereExpr};

use crate::definition::{CompiledSuite, DefinitionOriginFile, LoadedDefinition};
use crate::machine_output::json::{array, object, string};

const MAX_ARCHIVE_ENTRIES: usize = 100;
const MAX_ARCHIVE_BYTES: usize = 16 * 1024 * 1024 - 64 * 1024;

/// Content-addressed playground workspace bundles keyed by rule identifier.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct PlaygroundBundles {
    rules: BTreeMap<String, RuleBundle>,
    blobs: Vec<String>,
    blob_ids: BTreeMap<String, usize>,
}

#[derive(Debug, PartialEq, Eq)]
struct RuleBundle {
    definitions: Vec<BundleEntry>,
    files: Vec<BundleEntry>,
    cross_file: bool,
    omitted: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct BundleEntry {
    path: String,
    id: usize,
}

impl PlaygroundBundles {
    fn intern_blob(&mut self, text: String) -> usize {
        if let Some(&id) = self.blob_ids.get(&text) {
            return id;
        }
        let id = self.blobs.len();
        self.blob_ids.insert(text.clone(), id);
        self.blobs.push(text);
        id
    }

    /// Serializes all rule bundles into deterministic JSON for embedding in HTML reports.
    pub fn to_json(&self) -> String {
        let rules: Vec<(&str, String)> = self
            .rules
            .iter()
            .map(|(name, bundle)| (name.as_str(), bundle_json(bundle)))
            .collect();
        let rule_refs: Vec<(&str, String)> = rules.iter().map(|(k, v)| (*k, v.clone())).collect();
        object(&[
            ("rules", object(&rule_refs)),
            ("blobs", array(self.blobs.iter().map(|b| string(b)))),
        ])
    }
}

fn bundle_json(bundle: &RuleBundle) -> String {
    let entries = |items: &[BundleEntry]| {
        array(
            items
                .iter()
                .map(|item| object(&[("path", string(&item.path)), ("id", item.id.to_string())])),
        )
    };
    object(&[
        ("definitions", entries(&bundle.definitions)),
        ("files", entries(&bundle.files)),
        ("crossFile", bundle.cross_file.to_string()),
        ("omitted", bundle.omitted.to_string()),
    ])
}

/// Builds a playground bundle for every distinct rule present in `diagnostics`.
///
/// Only definition files needed to compile and run the rule are included, keeping their real
/// relative folder structure. Source files include the rule's violating files (plus matching
/// companion files for cross-file rules).
pub fn build_playground_bundles(
    loaded: &LoadedDefinition,
    diagnostics: &[Diagnostic],
    sources: &SourceTable,
    target_dir: Option<&Path>,
) -> PlaygroundBundles {
    let mut bundles = PlaygroundBundles::default();
    if loaded.origin_files.is_empty() || diagnostics.is_empty() {
        return bundles;
    }

    let index = OriginIndex::new(&loaded.origin_files);
    let mut seen = BTreeSet::new();

    for diagnostic in diagnostics {
        let rule_name = loaded.suite.interner.resolve(diagnostic.rule_id);
        if !seen.insert(rule_name.to_string()) {
            continue;
        }
        let Some(bundle) = build_single_rule_bundle(
            loaded,
            diagnostic,
            diagnostics,
            sources,
            target_dir,
            &index,
            &mut bundles,
        ) else {
            continue;
        };
        bundles.rules.insert(rule_name.to_string(), bundle);
    }

    bundles
}

fn build_single_rule_bundle(
    loaded: &LoadedDefinition,
    diagnostic: &Diagnostic,
    diagnostics: &[Diagnostic],
    sources: &SourceTable,
    target_dir: Option<&Path>,
    index: &OriginIndex,
    bundles: &mut PlaygroundBundles,
) -> Option<RuleBundle> {
    let rule_name = loaded.suite.interner.resolve(diagnostic.rule_id);
    let target = find_rule_target(rule_name, &loaded.suite, index)?;
    let eval_sources = expand_eval_sources(&target, &loaded.suite);
    let needed_defs = expand_definition_files(&target, &eval_sources, &loaded.origin_files, index);
    let def_files = build_definition_entries(&loaded.origin_files, target.owner_file, &needed_defs, index);

    let max_sources = MAX_ARCHIVE_ENTRIES.saturating_sub(def_files.len());
    let mut used_bytes: usize = def_files.iter().map(|(_, text)| text.len()).sum();
    let candidates = select_source_files(
        diagnostic.rule_id,
        target.cross_file,
        &eval_sources,
        &loaded.suite,
        diagnostics,
        sources,
    );
    let (file_entries, omitted) =
        pack_source_entries(candidates, sources, target_dir, max_sources, &mut used_bytes, bundles);
    let def_entries = def_files
        .into_iter()
        .map(|(path, text)| BundleEntry {
            path,
            id: bundles.intern_blob(text),
        })
        .collect();

    Some(RuleBundle {
        definitions: def_entries,
        files: file_entries,
        cross_file: target.cross_file,
        omitted,
    })
}

fn pack_source_entries(
    candidates: Vec<rspot_core::SourceId>,
    sources: &SourceTable,
    target_dir: Option<&Path>,
    max_sources: usize,
    used_bytes: &mut usize,
    bundles: &mut PlaygroundBundles,
) -> (Vec<BundleEntry>, usize) {
    let mut file_entries = Vec::new();
    let mut omitted = 0usize;

    for source_id in candidates {
        let file = sources.get(source_id);
        let Some(rel_path) = portable_path(file.path()) else {
            omitted += 1;
            continue;
        };
        if file_entries.len() >= max_sources {
            omitted += 1;
            continue;
        }
        let text = read_source_text(file.path(), file.text(), target_dir);
        if used_bytes.saturating_add(text.len()) > MAX_ARCHIVE_BYTES {
            omitted += 1;
            continue;
        }
        *used_bytes += text.len();
        file_entries.push(BundleEntry {
            path: rel_path,
            id: bundles.intern_blob(text),
        });
    }

    (file_entries, omitted)
}

struct OriginIndex {
    canonical_paths: Vec<PathBuf>,
    path_to_idx: BTreeMap<PathBuf, usize>,
    source_files: BTreeMap<String, usize>,
    define_files: BTreeMap<String, usize>,
    file_set_files: BTreeMap<String, usize>,
    derive_files: BTreeMap<(String, String), usize>,
    rule_files: BTreeMap<String, usize>,
}

impl OriginIndex {
    fn new(files: &[DefinitionOriginFile]) -> Self {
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

    fn resolve_import(&self, importer: &DefinitionOriginFile, raw_import: &str) -> Option<usize> {
        let joined = importer
            .path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(raw_import);
        let canonical = fs::canonicalize(&joined).unwrap_or(joined);
        self.path_to_idx.get(&canonical).copied()
    }
}

struct RuleTarget {
    owner_file: usize,
    initial_sources: BTreeSet<String>,
    cross_file: bool,
}

fn find_rule_target(rule_name: &str, suite: &CompiledSuite, index: &OriginIndex) -> Option<RuleTarget> {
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

fn expand_eval_sources(target: &RuleTarget, suite: &CompiledSuite) -> BTreeSet<String> {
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

fn expand_definition_files(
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

fn collect_expr_sources(expr: &WhereExpr, out: &mut BTreeSet<String>) {
    match expr {
        WhereExpr::String(_) | WhereExpr::Int(_) | WhereExpr::Bool(_) | WhereExpr::Capture(_) => {}
        WhereExpr::Not(inner) => collect_expr_sources(inner, out),
        WhereExpr::Compare { left, right, .. }
        | WhereExpr::And(left, right)
        | WhereExpr::Or(left, right)
        | WhereExpr::Concat(left, right)
        | WhereExpr::Sub(left, right) => {
            collect_expr_sources(left, out);
            collect_expr_sources(right, out);
        }
        WhereExpr::In { value, items, .. } => {
            collect_expr_sources(value, out);
            for item in items {
                collect_expr_sources(item, out);
            }
        }
        WhereExpr::Call { receiver, args, .. } => {
            collect_expr_sources(receiver, out);
            for arg in args {
                collect_expr_sources(arg, out);
            }
        }
        WhereExpr::Contains { .. } | WhereExpr::Count { .. } | WhereExpr::ItemCount { .. } | WhereExpr::Format(_) => {}
        WhereExpr::Quantify { predicate, .. } => collect_expr_sources(predicate, out),
        WhereExpr::Item { index, .. } => collect_expr_sources(index, out),
        WhereExpr::ExistsFact { query }
        | WhereExpr::CountFact { query }
        | WhereExpr::SumFact { query, .. }
        | WhereExpr::LookupFact { query, .. } => {
            out.insert(query.source.clone());
        }
        WhereExpr::Resolve { text, query } => {
            collect_expr_sources(text, out);
            out.insert(query.source.clone());
        }
    }
}

fn collect_file_defines(ast: &DefinitionAst, out: &mut BTreeSet<String>) {
    for decl in &ast.defines {
        collect_ast_defines(&decl.body, out);
    }
    for src in ast.all_sources() {
        for fact in &src.fact_decls {
            for field in &fact.computed {
                collect_ast_defines(&field.expr, out);
            }
        }
        for rule in &src.rules {
            if let Some(expr) = &rule.filter {
                collect_ast_defines(expr, out);
            }
        }
        for rule in &src.fact_rules {
            if let Some(expr) = &rule.filter {
                collect_ast_defines(expr, out);
            }
        }
    }
    for rule in &ast.derive_rules {
        if let Some(expr) = &rule.filter {
            collect_ast_defines(expr, out);
        }
        for field in &rule.computed {
            collect_ast_defines(&field.expr, out);
        }
    }
    for rule in &ast.join_rules {
        for exemption in &rule.exemptions {
            if let JoinExemptionAst::Condition(expr) = exemption {
                collect_ast_defines(expr, out);
            }
        }
    }
    for rule in &ast.group_rules {
        collect_ast_defines(&rule.filter, out);
    }
    for rule in &ast.query_rules {
        if let Some(expr) = &rule.filter {
            collect_ast_defines(expr, out);
        }
    }
}

fn collect_ast_defines(expr: &ExprAst, out: &mut BTreeSet<String>) {
    match expr {
        ExprAst::String(_)
        | ExprAst::Int(_)
        | ExprAst::Bool(_)
        | ExprAst::Capture { .. }
        | ExprAst::Contains { .. }
        | ExprAst::Count { .. }
        | ExprAst::GroupCount { .. }
        | ExprAst::GroupSum { .. }
        | ExprAst::ItemCount { .. }
        | ExprAst::ExistsFact { .. }
        | ExprAst::CountFact { .. }
        | ExprAst::SumFact { .. }
        | ExprAst::LookupFact { .. }
        | ExprAst::Format { .. } => {}
        ExprAst::Not(inner) => collect_ast_defines(inner, out),
        ExprAst::Compare { left, right, .. }
        | ExprAst::And(left, right)
        | ExprAst::Or(left, right)
        | ExprAst::Concat(left, right)
        | ExprAst::Sub(left, right) => {
            collect_ast_defines(left, out);
            collect_ast_defines(right, out);
        }
        ExprAst::In { value, items, .. } => {
            collect_ast_defines(value, out);
            for item in items {
                collect_ast_defines(item, out);
            }
        }
        ExprAst::Call { receiver, args, .. } => {
            collect_ast_defines(receiver, out);
            for arg in args {
                collect_ast_defines(arg, out);
            }
        }
        ExprAst::Quantify { predicate, .. } => collect_ast_defines(predicate, out),
        ExprAst::Item { index, .. } => collect_ast_defines(index, out),
        ExprAst::Resolve { text, .. } => collect_ast_defines(text, out),
        ExprAst::CallDefine { name, args, .. } => {
            out.insert(name.clone());
            for arg in args {
                collect_ast_defines(arg, out);
            }
        }
    }
}

fn collect_file_source_refs(ast: &DefinitionAst, out: &mut BTreeSet<String>) {
    for src in ast.all_sources() {
        for fact in &src.fact_decls {
            for field in &fact.computed {
                collect_ast_sources(&field.expr, out);
            }
        }
        for rule in &src.rules {
            if let Some(expr) = &rule.filter {
                collect_ast_sources(expr, out);
            }
        }
        for rule in &src.fact_rules {
            if let Some(expr) = &rule.filter {
                collect_ast_sources(expr, out);
            }
        }
    }
    for rule in &ast.derive_rules {
        out.insert(rule.left.source_name.clone());
        out.insert(rule.right.source_name.clone());
        for union in &rule.unions {
            out.insert(union.source_name.clone());
        }
        if let Some(expr) = &rule.filter {
            collect_ast_sources(expr, out);
        }
        for field in &rule.computed {
            collect_ast_sources(&field.expr, out);
        }
    }
    for rule in &ast.join_rules {
        out.insert(rule.left.source_name.clone());
        out.insert(rule.right.source_name.clone());
        for exemption in &rule.exemptions {
            match exemption {
                JoinExemptionAst::Related { fact, .. } => {
                    out.insert(fact.source_name.clone());
                }
                JoinExemptionAst::Condition(expr) => collect_ast_sources(expr, out),
            }
        }
    }
    for rule in &ast.group_rules {
        out.insert(rule.target.source_name.clone());
        collect_ast_sources(&rule.filter, out);
    }
    for rule in &ast.query_rules {
        out.insert(rule.target.source_name.clone());
        if let Some(expr) = &rule.filter {
            collect_ast_sources(expr, out);
        }
    }
    for rule in &ast.require_any_rules {
        out.insert(rule.target.source_name.clone());
    }
}

fn collect_ast_sources(expr: &ExprAst, out: &mut BTreeSet<String>) {
    match expr {
        ExprAst::String(_)
        | ExprAst::Int(_)
        | ExprAst::Bool(_)
        | ExprAst::Capture { .. }
        | ExprAst::Contains { .. }
        | ExprAst::Count { .. }
        | ExprAst::GroupSum { .. }
        | ExprAst::ItemCount { .. }
        | ExprAst::Format { .. } => {}
        ExprAst::GroupCount { fact: Some(fact), .. } => {
            out.insert(fact.source_name.clone());
        }
        ExprAst::GroupCount { fact: None, .. } => {}
        ExprAst::Not(inner) => collect_ast_sources(inner, out),
        ExprAst::Compare { left, right, .. }
        | ExprAst::And(left, right)
        | ExprAst::Or(left, right)
        | ExprAst::Concat(left, right)
        | ExprAst::Sub(left, right) => {
            collect_ast_sources(left, out);
            collect_ast_sources(right, out);
        }
        ExprAst::In { value, items, .. } => {
            collect_ast_sources(value, out);
            for item in items {
                collect_ast_sources(item, out);
            }
        }
        ExprAst::Call { receiver, args, .. } => {
            collect_ast_sources(receiver, out);
            for arg in args {
                collect_ast_sources(arg, out);
            }
        }
        ExprAst::CallDefine { args, .. } => {
            for arg in args {
                collect_ast_sources(arg, out);
            }
        }
        ExprAst::Quantify { predicate, .. } => collect_ast_sources(predicate, out),
        ExprAst::Item { index, .. } => collect_ast_sources(index, out),
        ExprAst::ExistsFact { query }
        | ExprAst::CountFact { query }
        | ExprAst::SumFact { query, .. }
        | ExprAst::LookupFact { query, .. } => {
            out.insert(query.target.source_name.clone());
        }
        ExprAst::Resolve { text, target, .. } => {
            collect_ast_sources(text, out);
            out.insert(target.source_name.clone());
        }
    }
}

fn build_definition_entries(
    files: &[DefinitionOriginFile],
    owner_file: usize,
    needed: &BTreeSet<usize>,
    index: &OriginIndex,
) -> Vec<(String, String)> {
    let (raw_paths, reserved_collision) = compute_definition_paths(owner_file, needed, index);
    let reachable_from_owner = reachable_imports(files, owner_file, needed, index);
    let owner_is_root_rules = raw_paths[&owner_file] == "rules.rspot";
    let need_shim = !owner_is_root_rules || reserved_collision || reachable_from_owner.len() < needed.len();

    let mut used = BTreeSet::new();
    if need_shim {
        used.insert("rules.rspot".to_string());
    }
    let zip_paths: BTreeMap<usize, String> = raw_paths
        .iter()
        .map(|(&idx, candidate)| (idx, uniquify_rspot_path(candidate, &mut used)))
        .collect();

    let mut result = Vec::with_capacity(needed.len() + usize::from(need_shim));
    if need_shim {
        let roots = entry_roots(files, owner_file, needed, &reachable_from_owner, index);
        let shim = roots
            .into_iter()
            .map(|idx| format!("import \"{}\"\n", zip_paths[&idx]))
            .collect::<String>();
        result.push(("rules.rspot".to_string(), shim));
    }

    let ordered: Vec<usize> = if need_shim {
        needed.iter().copied().collect()
    } else {
        std::iter::once(owner_file)
            .chain(needed.iter().copied().filter(|&idx| idx != owner_file))
            .collect()
    };
    for idx in ordered {
        let text = rewrite_imports(&files[idx], idx, needed, &zip_paths, index);
        result.push((zip_paths[&idx].clone(), text));
    }

    result
}

// Preserve real relative folder paths from the common ancestor of all needed definition files.
fn compute_definition_paths(
    owner_file: usize,
    needed: &BTreeSet<usize>,
    index: &OriginIndex,
) -> (BTreeMap<usize, String>, bool) {
    let needed_paths: Vec<PathBuf> = needed.iter().map(|&idx| index.canonical_paths[idx].clone()).collect();
    let common_dir = common_ancestor_dir(&needed_paths);
    let mut raw_paths = BTreeMap::new();
    let mut reserved_collision = false;

    for &idx in needed {
        let path = &index.canonical_paths[idx];
        let rel = common_dir
            .as_deref()
            .and_then(|base| path.strip_prefix(base).ok())
            .and_then(|p| portable_path(&p.to_string_lossy()))
            .unwrap_or_else(|| fallback_def_path(path));
        let mut clean = if rel.ends_with(".rspot") {
            rel
        } else {
            format!("{rel}.rspot")
        };
        if clean.starts_with("files/") {
            clean = format!("defs/{clean}");
        }
        if idx != owner_file && clean == "rules.rspot" {
            reserved_collision = true;
        }
        raw_paths.insert(idx, clean);
    }

    (raw_paths, reserved_collision)
}

fn entry_roots(
    files: &[DefinitionOriginFile],
    owner_file: usize,
    needed: &BTreeSet<usize>,
    reachable_from_owner: &BTreeSet<usize>,
    index: &OriginIndex,
) -> Vec<usize> {
    let mut covered = reachable_from_owner.clone();
    let mut roots = vec![owner_file];
    for &idx in needed {
        if covered.contains(&idx) {
            continue;
        }
        let extra = reachable_imports(files, idx, needed, index);
        covered.extend(extra);
        roots.push(idx);
    }
    roots
}

fn reachable_imports(
    files: &[DefinitionOriginFile],
    start: usize,
    needed: &BTreeSet<usize>,
    index: &OriginIndex,
) -> BTreeSet<usize> {
    let mut visited = BTreeSet::new();
    let mut stack = vec![start];
    while let Some(idx) = stack.pop() {
        if !visited.insert(idx) {
            continue;
        }
        for import in &files[idx].ast.imports {
            if let Some(target) = index.resolve_import(&files[idx], &import.value)
                && needed.contains(&target)
            {
                stack.push(target);
            }
        }
    }
    visited
}

fn common_ancestor_dir(paths: &[PathBuf]) -> Option<PathBuf> {
    let mut iter = paths.iter();
    let first = iter.next()?.parent()?.components().collect::<Vec<_>>();
    let mut prefix_len = first.len();
    for path in iter {
        let parent = path.parent()?;
        let shared = parent
            .components()
            .zip(first.iter())
            .take_while(|(a, b)| a == *b)
            .count();
        prefix_len = prefix_len.min(shared);
    }
    if prefix_len == 0 {
        return None;
    }
    let mut common = PathBuf::new();
    for component in &first[..prefix_len] {
        common.push(component.as_os_str());
    }
    Some(common)
}

fn fallback_def_path(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "imported.rspot".to_string());
    portable_path(&name).unwrap_or_else(|| "imported.rspot".to_string())
}

fn uniquify_rspot_path(candidate: &str, used: &mut BTreeSet<String>) -> String {
    if used.insert(candidate.to_string()) {
        return candidate.to_string();
    }
    let stem = candidate.strip_suffix(".rspot").unwrap_or(candidate);
    let mut n = 2usize;
    loop {
        let next = format!("{stem}_{n}.rspot");
        if used.insert(next.clone()) {
            return next;
        }
        n += 1;
    }
}

fn rewrite_imports(
    file: &DefinitionOriginFile,
    file_idx: usize,
    needed: &BTreeSet<usize>,
    zip_paths: &BTreeMap<usize, String>,
    index: &OriginIndex,
) -> String {
    let mut text = file.text.clone();
    let from_path = &zip_paths[&file_idx];
    let mut imports: Vec<_> = file.ast.imports.iter().collect();
    imports.sort_by_key(|item| std::cmp::Reverse(item.span.start));

    for import in imports {
        let target = index.resolve_import(file, &import.value);
        match target.filter(|idx| needed.contains(idx)) {
            Some(target_idx) => {
                let rel = relative_zip_path(from_path, &zip_paths[&target_idx]);
                let start = import.span.start as usize;
                let end = import.span.end as usize;
                if end <= text.len() && start <= end {
                    text.replace_range(start..end, &format!("\"{rel}\""));
                }
            }
            None => remove_line_containing(&mut text, import.span.start as usize),
        }
    }
    text
}

fn relative_zip_path(from_file: &str, to_file: &str) -> String {
    let from_parts: Vec<&str> = from_file.split('/').collect();
    let to_parts: Vec<&str> = to_file.split('/').collect();
    let from_dir = &from_parts[..from_parts.len().saturating_sub(1)];
    let to_dir = &to_parts[..to_parts.len().saturating_sub(1)];
    let common = from_dir.iter().zip(to_dir.iter()).take_while(|(a, b)| a == b).count();
    let mut parts = Vec::with_capacity((from_dir.len() - common) + (to_parts.len() - common));
    parts.extend(std::iter::repeat_n("..", from_dir.len() - common));
    parts.extend(to_parts[common..].iter().copied());
    parts.join("/")
}

fn remove_line_containing(text: &mut String, byte_pos: usize) {
    let pos = byte_pos.min(text.len());
    let start = text[..pos].rfind('\n').map_or(0, |idx| idx + 1);
    let end = text[pos..].find('\n').map_or(text.len(), |offset| pos + offset + 1);
    text.replace_range(start..end, "");
}

fn select_source_files(
    rule_id: rspot_core::Symbol,
    cross_file: bool,
    eval_sources: &BTreeSet<String>,
    suite: &CompiledSuite,
    diagnostics: &[Diagnostic],
    sources: &SourceTable,
) -> Vec<rspot_core::SourceId> {
    let mut selected = Vec::new();
    let mut seen = BTreeSet::new();

    for diagnostic in diagnostics {
        if diagnostic.rule_id != rule_id {
            continue;
        }
        if let Some(loc) = diagnostic.location
            && seen.insert(loc.source.0)
        {
            selected.push(loc.source);
        }
    }

    if !cross_file {
        return selected;
    }

    for idx in 0..sources.len() {
        let id = rspot_core::SourceId(idx as u32);
        if seen.contains(&id.0) {
            continue;
        }
        let path = sources.get(id).path();
        let matches = suite.plans.iter().any(|plan| {
            let name = suite.interner.resolve(plan.name);
            eval_sources.contains(name) && (plan.matches_path(path) || suite.plans.len() == 1)
        });
        if matches {
            seen.insert(id.0);
            selected.push(id);
        }
    }

    selected
}

fn read_source_text(rel_path: &str, cached_text: &str, target_dir: Option<&Path>) -> String {
    if !cached_text.is_empty() {
        return cached_text.to_string();
    }
    let Some(dir) = target_dir else {
        return String::new();
    };
    fs::read_to_string(dir.join(rel_path)).unwrap_or_default()
}

fn portable_path(raw: &str) -> Option<String> {
    let normalized = raw.trim().replace('\\', "/");
    if normalized.is_empty()
        || normalized
            .chars()
            .any(|ch| matches!(ch, '\x00'..='\x1f' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
    {
        return None;
    }
    let path = Path::new(&normalized);
    if path.is_absolute() {
        return None;
    }
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_str()?.to_string()),
            _ => return None,
        }
    }
    if parts.is_empty() {
        return None;
    }
    Some(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::atomic::{AtomicU64, Ordering};

    use rspot_core::{Diagnostic, DiagnosticLocation, Severity, SourceTable, Span};

    use super::build_playground_bundles;
    use crate::definition::load_definition;

    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            static SEQ: AtomicU64 = AtomicU64::new(0);
            let id = SEQ.fetch_add(1, Ordering::Relaxed);
            let root = std::env::temp_dir().join(format!("rspot_pg_bundle_{label}_{}_{id}", std::process::id()));
            std::fs::create_dir_all(&root).unwrap();
            Self(root)
        }

        fn write(&self, rel: &str, text: &str) -> std::path::PathBuf {
            let full = self.0.join(rel);
            if let Some(parent) = full.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(&full, text).unwrap();
            full
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn diag(loaded: &crate::definition::LoadedDefinition, rule: &str, source: rspot_core::SourceId) -> Diagnostic {
        let rule_id = loaded
            .suite
            .plans
            .iter()
            .flat_map(|p| {
                p.rules
                    .iter()
                    .map(|r| r.id)
                    .chain(p.fact_rules.iter().map(|r| r.id))
                    .chain(p.unique_rules.iter().map(|r| r.id))
            })
            .chain(loaded.suite.joins.iter().map(|r| r.id))
            .chain(loaded.suite.groups.iter().map(|r| r.id))
            .chain(loaded.suite.queries.iter().map(|r| r.id))
            .chain(loaded.suite.require_any.iter().map(|r| r.id))
            .find(|&id| loaded.suite.interner.resolve(id) == rule)
            .unwrap();
        Diagnostic {
            rule_id,
            severity: Severity::Error,
            location: Some(DiagnosticLocation {
                source,
                span: Span::new(0, 1),
            }),
            message: "msg".into(),
            why: None,
        }
    }

    #[test]
    fn build_single_file_rule_includes_only_flagged_source_file() {
        // Arrange.
        let dir = TempDir::new("single_file");
        let def = dir.write(
            "rules.rspot",
            r#"source js from "*.js" { error NO_EVAL forbid "eval" message "m" }"#,
        );
        let loaded = load_definition(&def).unwrap();
        let mut sources = SourceTable::new();
        let flagged = sources.add("bad.js", "eval()");
        sources.add("clean.js", "const x = 1;");
        let diagnostics = [diag(&loaded, "NO_EVAL", flagged)];

        // Act.
        let bundles = build_playground_bundles(&loaded, &diagnostics, &sources, None);
        let bundle = &bundles.rules["NO_EVAL"];

        // Assert.
        let files: Vec<&str> = bundle.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(files, vec!["bad.js"]);
        assert!(!bundle.cross_file);
    }

    #[test]
    fn build_imported_suite_keeps_relevant_folders_and_omits_unrelated_files() {
        // Arrange.
        let dir = TempDir::new("imports");
        dir.write("common/helpers.rspot", "define is_bad(x) = x == \"eval\"");
        dir.write(
            "policies/security.rspot",
            concat!(
                "import \"../common/helpers.rspot\"\n",
                "source js from \"*.js\" { error NO_EVAL forbid x:\"eval\" where is_bad(x) message \"m\" }",
            ),
        );
        dir.write(
            "policies/style.rspot",
            "source txt from \"*.txt\" { warn NO_TODO forbid \"TODO\" message \"m\" }",
        );
        let root = dir.write(
            "rules.rspot",
            "import \"policies/security.rspot\"\nimport \"policies/style.rspot\"\n",
        );
        let loaded = load_definition(&root).unwrap();
        let mut sources = SourceTable::new();
        let bad = sources.add("app.js", "eval()");
        let diagnostics = [diag(&loaded, "NO_EVAL", bad)];

        // Act.
        let bundles = build_playground_bundles(&loaded, &diagnostics, &sources, None);
        let defs = &bundles.rules["NO_EVAL"].definitions;
        let paths: Vec<&str> = defs.iter().map(|d| d.path.as_str()).collect();
        let files: Vec<&str> = bundles.rules["NO_EVAL"].files.iter().map(|f| f.path.as_str()).collect();

        // Assert.
        assert_eq!(
            paths,
            vec!["rules.rspot", "common/helpers.rspot", "policies/security.rspot"]
        );
        assert_eq!(bundles.blobs[defs[0].id], "import \"policies/security.rspot\"\n");
        assert_eq!(files, vec!["app.js"]);
    }

    #[test]
    fn build_sibling_dependency_adds_needed_file_to_entry_shim() {
        // Arrange.
        let dir = TempDir::new("sibling_dep");
        dir.write("common/helpers.rspot", "define is_bad(x) = x == \"eval\"");
        dir.write(
            "policies/security.rspot",
            "source js from \"*.js\" { error NO_EVAL forbid x:\"eval\" where is_bad(x) message \"m\" }",
        );
        dir.write(
            "policies/style.rspot",
            "source txt from \"*.txt\" { warn NO_TODO forbid \"TODO\" message \"m\" }",
        );
        let root = dir.write(
            "rules.rspot",
            "import \"common/helpers.rspot\"\nimport \"policies/security.rspot\"\nimport \"policies/style.rspot\"\n",
        );
        let loaded = load_definition(&root).unwrap();
        let mut sources = SourceTable::new();
        let bad = sources.add("app.js", "eval()");
        let diagnostics = [diag(&loaded, "NO_EVAL", bad)];

        // Act.
        let bundles = build_playground_bundles(&loaded, &diagnostics, &sources, None);
        let defs = &bundles.rules["NO_EVAL"].definitions;
        let paths: Vec<&str> = defs.iter().map(|d| d.path.as_str()).collect();

        // Assert.
        assert_eq!(
            paths,
            vec!["rules.rspot", "common/helpers.rspot", "policies/security.rspot"]
        );
        assert_eq!(
            bundles.blobs[defs[0].id],
            "import \"policies/security.rspot\"\nimport \"common/helpers.rspot\"\n"
        );
    }

    #[test]
    fn build_cross_file_join_includes_companion_source_files() {
        // Arrange.
        let dir = TempDir::new("join");
        let def = dir.write(
            "rules.rspot",
            r#"source api from "*.api" {
  fact Route match "route" name:ident
}
source doc from "*.doc" {
  fact Doc match "doc" name:ident
}
error MISSING_DOC require api.Route matching doc.Doc on (name) message "Missing doc."
"#,
        );
        let loaded = load_definition(&def).unwrap();
        let mut sources = SourceTable::new();
        let api = sources.add("users.api", "route users");
        sources.add("other.doc", "doc orders");
        sources.add("unrelated.txt", "hello");
        let diagnostics = [diag(&loaded, "MISSING_DOC", api)];

        // Act.
        let bundles = build_playground_bundles(&loaded, &diagnostics, &sources, None);
        let files: Vec<&str> = bundles.rules["MISSING_DOC"]
            .files
            .iter()
            .map(|f| f.path.as_str())
            .collect();

        // Assert.
        assert_eq!(files, vec!["users.api", "other.doc"]);
        assert!(bundles.rules["MISSING_DOC"].cross_file);
    }

    #[test]
    fn build_empty_cached_file_reads_content_from_target_dir() {
        // Arrange.
        let dir = TempDir::new("warm_cache");
        let def = dir.write(
            "rules.rspot",
            r#"source api from "*.api" { fact Route match "route" name:ident }
source doc from "*.doc" { fact Doc match "doc" name:ident }
error MISSING_DOC require api.Route matching doc.Doc on (name) message "m"
"#,
        );
        dir.write("users.api", "route users");
        dir.write("orders.doc", "doc orders");
        let loaded = load_definition(&def).unwrap();
        let mut sources = SourceTable::new();
        let api = sources.add("users.api", "route users");
        sources.add("orders.doc", "");
        let diagnostics = [diag(&loaded, "MISSING_DOC", api)];

        // Act.
        let bundles = build_playground_bundles(&loaded, &diagnostics, &sources, Some(Path::new(&dir.0)));
        let doc_entry = bundles.rules["MISSING_DOC"]
            .files
            .iter()
            .find(|f| f.path == "orders.doc")
            .unwrap();

        // Assert.
        assert_eq!(bundles.blobs[doc_entry.id], "doc orders");
    }

    #[test]
    fn build_over_entry_limit_prioritizes_flagged_file_and_records_omitted() {
        // Arrange.
        let dir = TempDir::new("limit");
        let def = dir.write(
            "rules.rspot",
            r#"source txt from "*.txt" {
  fact Item match name:ident
  error DUP unique Item by (name) message "dup"
}"#,
        );
        let loaded = load_definition(&def).unwrap();
        let mut sources = SourceTable::new();
        for idx in 0..105 {
            sources.add(format!("f{idx:03}.txt"), "dup");
        }
        let flagged = rspot_core::SourceId(104);
        let diagnostics = [diag(&loaded, "DUP", flagged)];

        // Act.
        let bundles = build_playground_bundles(&loaded, &diagnostics, &sources, None);
        let bundle = &bundles.rules["DUP"];

        // Assert.
        assert_eq!(bundle.files.len(), 99);
        assert_eq!(bundle.files[0].path, "f104.txt");
        assert_eq!(bundle.omitted, 6);
    }
}
