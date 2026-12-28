// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Best-effort persistent per-file analysis, independent of cross-file checks.
mod codec;
#[cfg(test)]
mod tests;

use std::fs;
use std::path::{Path, PathBuf};

use rspot_core::{EvalError, SourceEval, SourceFile};

/// Cache namespace tied to the complete definition and cache format version.
pub struct AnalysisCache {
    root: PathBuf,
    definition: String,
}

impl AnalysisCache {
    /// Creates a cache handle without accessing the filesystem.
    pub fn new(root: &Path, definition: &str) -> Self {
        Self {
            root: root.join(".spot-cache"),
            definition: format!("rspot-cache-1:{}:{definition}", env!("CARGO_PKG_VERSION")),
        }
    }

    /// Evaluates a file or restores its diagnostics and facts from a valid entry.
    pub fn evaluate(
        &self,
        file: &SourceFile,
        options: CacheOptions,
        evaluate: impl FnOnce() -> Result<SourceEval, Vec<EvalError>>,
    ) -> Result<SourceEval, Vec<EvalError>> {
        let key = format!(
            "{:?}",
            (
                &self.definition,
                options.plan_index,
                options.need_facts,
                file.path(),
                file.text()
            )
        );
        let path = self.root.join(format!("{:016x}.bin", hash(key.as_bytes())));
        if let Some(result) = fs::read(&path)
            .ok()
            .and_then(|bytes| codec::decode(&bytes, &key, file, options.symbol_count))
        {
            return Ok(result);
        }

        let result = evaluate()?;
        let bytes = codec::encode(&key, &result);
        // A failed or interrupted write only causes a miss; the decoder validates the whole entry.
        let _ = fs::create_dir_all(&self.root).and_then(|()| fs::write(path, bytes));

        Ok(result)
    }
}

/// Per-plan cache identity and evaluation settings.
#[derive(Clone, Copy)]
pub struct CacheOptions {
    /// Declaration index, distinguishing overlapping source plans.
    pub plan_index: usize,
    /// Whether downstream checks require extracted facts.
    pub need_facts: bool,
    /// Number of symbols available to validate decoded diagnostic IDs.
    pub symbol_count: usize,
}

fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
    })
}
