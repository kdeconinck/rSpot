// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Builds minimal per-rule playground bundles preserving the relevant rule folder structure.
mod index;
mod paths;
mod refs;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use rspot_core::{Diagnostic, SourceTable};

use crate::definition::{CompiledSuite, LoadedDefinition};
use crate::machine_output::json::{array, object, string};

use index::{OriginIndex, expand_definition_files, expand_eval_sources, find_rule_target};
use paths::{build_definition_entries, portable_path};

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
