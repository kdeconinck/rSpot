// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Best-effort persistent per-file analysis, independent of cross-file checks.
mod codec;
#[cfg(test)]
mod tests;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rspot_core::{EvalError, SourceEval, SourceFile};

/// Cache namespace tied to the complete definition and cache format version.
pub struct AnalysisCache {
    root: PathBuf,
    def_digest: Digest128,
    def_len: u64,
}

impl AnalysisCache {
    /// Creates a cache handle without accessing the filesystem.
    pub fn new(root: &Path, definition: &str) -> Self {
        let namespaced = format!("rspot-cache-2:{}:{definition}", env!("CARGO_PKG_VERSION"));
        Self {
            root: root.join(".spot-cache"),
            def_digest: hash128(namespaced.as_bytes()),
            def_len: namespaced.len() as u64,
        }
    }

    /// Evaluates a file or restores its diagnostics and facts from a valid entry.
    pub fn evaluate(
        &self,
        file: &SourceFile,
        options: CacheOptions,
        evaluate: impl FnOnce() -> Result<SourceEval, Vec<EvalError>>,
    ) -> Result<SourceEval, Vec<EvalError>> {
        let file_bytes = file.text().as_bytes();
        let key = EntryKey {
            def_digest: self.def_digest,
            def_len: self.def_len,
            plan_index: options.plan_index as u32,
            need_facts: options.need_facts,
            path: file.path(),
            file_digest: hash128(file_bytes),
            file_len: file_bytes.len() as u64,
        };
        let slot = entry_slot(&key);
        let path = self.root.join(format!("{slot:016x}.bin"));
        if let Some(result) = fs::read(&path)
            .ok()
            .and_then(|bytes| codec::decode(&bytes, &key, file, options.symbol_count))
        {
            return Ok(result);
        }

        let result = evaluate()?;
        let bytes = codec::encode(&key, &result);
        // A failed or interrupted write only causes a miss; the decoder validates the whole entry.
        write_entry(&self.root, &path, &bytes);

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

/// Compact validation key stored at the head of each cache entry.
#[derive(Clone, Copy)]
pub(super) struct EntryKey<'a> {
    pub(super) def_digest: Digest128,
    pub(super) def_len: u64,
    pub(super) plan_index: u32,
    pub(super) need_facts: bool,
    pub(super) path: &'a str,
    pub(super) file_digest: Digest128,
    pub(super) file_len: u64,
}

/// Two-lane 128-bit digest for fast definition, content, and integrity checks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Digest128 {
    pub(super) lo: u64,
    pub(super) hi: u64,
}

fn entry_slot(key: &EntryKey<'_>) -> u64 {
    let mut header = [0u8; 29];
    header[0..8].copy_from_slice(&key.def_digest.lo.to_le_bytes());
    header[8..16].copy_from_slice(&key.def_digest.hi.to_le_bytes());
    header[16..24].copy_from_slice(&key.def_len.to_le_bytes());
    header[24..28].copy_from_slice(&key.plan_index.to_le_bytes());
    header[28] = u8::from(key.need_facts);

    let header_hash = hash128(&header);
    let path_hash = hash128(key.path.as_bytes());
    mix64(header_hash.lo ^ path_hash.lo.rotate_left(17) ^ path_hash.hi.rotate_right(11))
}

fn write_entry(root: &Path, path: &Path, bytes: &[u8]) {
    if let Err(err) = fs::write(path, bytes)
        && err.kind() == io::ErrorKind::NotFound
    {
        let _ = fs::create_dir_all(root).and_then(|()| fs::write(path, bytes));
    }
}

pub(super) fn hash128(bytes: &[u8]) -> Digest128 {
    const K0: u64 = 0x9e3779b97f4a7c15;
    const K1: u64 = 0xbf58476d1ce4e5b9;
    const K2: u64 = 0x94d049bb133111eb;

    let mut lo = 0xcbf29ce484222325u64 ^ bytes.len() as u64;
    let mut hi = 0x517cc1b727220a95u64 ^ (bytes.len() as u64).wrapping_mul(K0);

    let mut chunks = bytes.chunks_exact(8);
    for chunk in &mut chunks {
        let word = u64::from_le_bytes(chunk.try_into().expect("chunk has 8 bytes"));
        lo = (lo ^ word).wrapping_mul(K1).rotate_left(27);
        hi = hi.wrapping_add(word.wrapping_mul(K2)).rotate_left(31);
    }

    let rem = chunks.remainder();
    if !rem.is_empty() {
        let mut tail = [0u8; 8];
        tail[..rem.len()].copy_from_slice(rem);
        let word = u64::from_le_bytes(tail);
        lo = (lo ^ word).wrapping_mul(K1).rotate_left(27);
        hi = hi.wrapping_add(word.wrapping_mul(K2)).rotate_left(31);
    }

    Digest128 {
        lo: mix64(lo ^ hi.rotate_left(13)),
        hi: mix64(hi ^ lo.rotate_right(19)),
    }
}

fn mix64(mut value: u64) -> u64 {
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}
