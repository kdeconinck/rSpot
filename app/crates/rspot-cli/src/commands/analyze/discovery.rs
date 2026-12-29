// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Source file discovery, glob pruning, and filesystem reads for `rspot analyze`.
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use rspot_core::{CompiledGlob, SourcePlan, SourceTable};

use crate::cache::FileMeta;
use crate::definition::CompiledSuite;
use crate::files::collect_files_matching_entries;

pub(super) struct DiscoveredFile {
    pub(super) path: PathBuf,
    pub(super) relative: String,
    pub(super) meta: FileMeta,
}

struct PlanGlobMatcher {
    includes: Vec<CompiledGlob>,
    excludes: Vec<CompiledGlob>,
}

impl PlanGlobMatcher {
    fn from_plans(plans: &[SourcePlan]) -> Vec<Self> {
        plans
            .iter()
            .map(|plan| Self {
                includes: plan.includes.iter().map(|pattern| CompiledGlob::new(pattern)).collect(),
                excludes: plan.excludes.iter().map(|pattern| CompiledGlob::new(pattern)).collect(),
            })
            .collect()
    }

    fn may_match_dir_entry(&self, dir: &[&str], entry: &str) -> bool {
        self.includes.iter().any(|glob| glob.may_match_dir_entry(dir, entry))
            && !self.excludes.iter().any(|glob| glob.excludes_subtree_entry(dir, entry))
    }

    fn matches_entry(&self, dir: &[&str], entry: &str) -> bool {
        self.includes.iter().any(|glob| glob.matches_entry(dir, entry))
            && !self.excludes.iter().any(|glob| glob.matches_entry(dir, entry))
    }
}

pub(super) fn discover_sources(suite: &CompiledSuite, root: &Path) -> Result<Vec<DiscoveredFile>, String> {
    let matchers = PlanGlobMatcher::from_plans(&suite.plans);
    let paths = collect_files_matching_entries(
        root,
        |dir, entry| matchers.iter().any(|matcher| matcher.may_match_dir_entry(dir, entry)),
        |dir, entry| matchers.iter().any(|matcher| matcher.matches_entry(dir, entry)),
    )
    .map_err(|err| format!("Cannot scan '{}': {err}.", root.display()))?;

    let mut discovered = Vec::with_capacity(paths.len());

    for path in paths {
        let metadata = fs::metadata(&path).map_err(|err| format!("Cannot stat '{}': {err}.", path.display()))?;
        let relative = relative_display(root, &path);

        discovered.push(DiscoveredFile {
            path,
            relative,
            meta: FileMeta::from_metadata(&metadata),
        });
    }

    Ok(discovered)
}

pub(crate) fn load_sources(suite: &CompiledSuite, root: &Path) -> Result<SourceTable, String> {
    let matchers = PlanGlobMatcher::from_plans(&suite.plans);
    let paths = collect_files_matching_entries(
        root,
        |dir, entry| matchers.iter().any(|matcher| matcher.may_match_dir_entry(dir, entry)),
        |dir, entry| matchers.iter().any(|matcher| matcher.matches_entry(dir, entry)),
    )
    .map_err(|err| format!("Cannot scan '{}': {err}.", root.display()))?;

    let mut table = SourceTable::new();

    for path in paths {
        let relative = relative_display(root, &path);
        let content = fs::read_to_string(&path).map_err(|err| format!("Cannot read '{}': {err}.", path.display()))?;

        table.add(relative, content);
    }

    Ok(table)
}

pub(super) fn read_file_with_meta(path: &Path) -> std::io::Result<(String, FileMeta)> {
    let mut file = fs::File::open(path)?;
    let meta = FileMeta::from_metadata(&file.metadata()?);
    let mut text = String::new();

    file.read_to_string(&mut text)?;

    Ok((text, meta))
}

fn relative_display(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}
