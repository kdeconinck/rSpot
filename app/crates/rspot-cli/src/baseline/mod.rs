// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Content-fingerprinted baseline files for incremental adoption on existing repositories.
mod codec;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use rspot_core::{Diagnostic, Interner, SourceTable};

const BASELINE_VERSION: u64 = 1;

/// Snapshot of accepted findings keyed by `(path, rule_id, fingerprint)` with occurrence counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Baseline {
    /// Sorted baseline entries.
    pub entries: Vec<BaselineEntry>,
}

/// Aggregated baseline entry representing one or more identical accepted findings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaselineEntry {
    /// Rule identifier that emitted the finding.
    pub rule_id: String,

    /// Normalized relative file path (`/` separators).
    pub path: String,

    /// Content-based FNV-1a hex fingerprint independent of line numbers.
    pub fingerprint: String,

    /// Number of matching occurrences tolerated in `path`.
    pub count: usize,
}

impl Baseline {
    /// Builds a deterministic baseline snapshot from `diagnostics`.
    pub fn from_diagnostics(diagnostics: &[Diagnostic], sources: &SourceTable, interner: &Interner) -> Self {
        let mut counts: BTreeMap<(String, String, String), usize> = BTreeMap::new();

        for diagnostic in diagnostics {
            let key = diagnostic_key(diagnostic, sources, interner);
            *counts.entry(key).or_insert(0) += 1;
        }

        let entries = counts
            .into_iter()
            .map(|((path, rule_id, fingerprint), count)| BaselineEntry {
                rule_id,
                path,
                fingerprint,
                count,
            })
            .collect();

        Self { entries }
    }

    /// Removes diagnostics covered by this baseline (respecting counts) and returns the number removed.
    pub fn filter_diagnostics(
        &self,
        diagnostics: &mut Vec<Diagnostic>,
        sources: &SourceTable,
        interner: &Interner,
    ) -> usize {
        if diagnostics.is_empty() || self.entries.is_empty() {
            return 0;
        }

        let mut remaining: BTreeMap<(String, String, String), usize> = self
            .entries
            .iter()
            .map(|entry| {
                (
                    (entry.path.clone(), entry.rule_id.clone(), entry.fingerprint.clone()),
                    entry.count,
                )
            })
            .collect();

        let before = diagnostics.len();
        diagnostics.retain(|diagnostic| {
            let key = diagnostic_key(diagnostic, sources, interner);
            if let Some(budget) = remaining.get_mut(&key)
                && *budget > 0
            {
                *budget -= 1;
                return false;
            }
            true
        });

        before - diagnostics.len()
    }

    /// Reads and validates a baseline JSON file from `path`.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text =
            fs::read_to_string(path).map_err(|err| format!("Cannot read baseline '{}': {err}.", path.display()))?;

        codec::decode(&text).map_err(|err| format!("Invalid baseline '{}': {err}", path.display()))
    }

    /// Writes this baseline as deterministic JSON to `path`, creating parent directories if needed.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)
                .map_err(|err| format!("Cannot create directory for baseline '{}': {err}.", path.display()))?;
        }

        let text = codec::encode(self);
        fs::write(path, text).map_err(|err| format!("Cannot write baseline '{}': {err}.", path.display()))
    }
}

fn diagnostic_key(diagnostic: &Diagnostic, sources: &SourceTable, interner: &Interner) -> (String, String, String) {
    let rule_id = interner.resolve(diagnostic.rule_id).to_string();
    let (path, snippet) = match diagnostic.location {
        Some(loc) => {
            let file = sources.get(loc.source);
            (file.path().to_string(), loc.span.slice(file.text()))
        }
        None => (String::new(), ""),
    };
    let fingerprint = fingerprint_finding(&rule_id, snippet, &diagnostic.message);

    (path, rule_id, fingerprint)
}

fn fingerprint_finding(rule_id: &str, snippet: &str, message: &str) -> String {
    let normalized_snippet = normalize_text(snippet);
    let normalized_message = normalize_text(message);
    let mut hash: u64 = 0xcbf29ce484222325;

    for part in [rule_id, &normalized_snippet, &normalized_message] {
        for byte in part.as_bytes() {
            hash = (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
        }
        hash = (hash ^ 0xff).wrapping_mul(0x100000001b3);
    }

    format!("{hash:016x}")
}

fn normalize_text(text: &str) -> String {
    text.replace("\r\n", "\n").trim().to_string()
}
