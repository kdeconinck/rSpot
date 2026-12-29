// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Best-effort persistent per-file analysis index, independent of cross-file checks.
mod codec;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use rspot_core::{EvalError, SourceEval, SourceFile, SourceId};

use codec::{EntryHeader, EntryMap, StatStamp, StoredEntry, StoredPayload};

const INDEX_FILE: &str = "index.bin";

/// Minimum gap between a file's mtime and cache verification time before trusting stat-only hits.
///
/// Guards against same-tick overwrites on coarse filesystems (1s POSIX ticks, 4ms Linux jiffies, 2s FAT).
const RACY_WINDOW_SECS: i64 = 2;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Single-file cache index tied to the complete definition and cache format version.
///
/// Initial entry headers are immutable for lock-free parallel lookups; warm hits move payloads
/// out via per-slot mutexes so zero fact/diagnostic data is cloned on a clean run.
pub struct AnalysisCache {
    root: PathBuf,
    def_digest: Digest128,
    def_len: u64,
    loaded: HashMap<String, Vec<LoadedSlot>>,
    staged: Mutex<StagedUpdates>,
}

struct LoadedSlot {
    header: EntryHeader,
    payload: Mutex<Option<StoredPayload>>,
}

#[derive(Default)]
struct StagedUpdates {
    entries: EntryMap,
    dirty: bool,
}

impl AnalysisCache {
    /// Loads the cache index if present and valid; otherwise starts with an empty cache.
    pub fn new(root: &Path, definition: &str) -> Self {
        let namespaced = format!("rspot-cache-4:{}:{definition}", env!("CARGO_PKG_VERSION"));
        let def_digest = hash128(namespaced.as_bytes());
        let def_len = namespaced.len() as u64;
        let cache_root = root.join(".spot-cache");
        let raw = fs::read(cache_root.join(INDEX_FILE))
            .ok()
            .and_then(|bytes| codec::decode_index(&bytes, def_digest, def_len))
            .unwrap_or_default();
        let loaded = raw
            .into_iter()
            .map(|(path, items)| {
                let slots = items
                    .into_iter()
                    .map(|entry| LoadedSlot {
                        header: entry.header,
                        payload: Mutex::new(Some(entry.payload)),
                    })
                    .collect();
                (path, slots)
            })
            .collect();

        Self {
            root: cache_root,
            def_digest,
            def_len,
            loaded,
            staged: Mutex::new(StagedUpdates::default()),
        }
    }

    /// Moves a cached entry into a [`SourceEval`] without reading file text or cloning payload data.
    pub fn try_take_fast(
        &self,
        source_id: SourceId,
        path: &str,
        meta: FileMeta,
        options: CacheOptions,
    ) -> Option<SourceEval> {
        let mtime = meta.mtime?;
        let slot = find_slot(&self.loaded, path, options)?;
        if slot.header.file_len != meta.len {
            return None;
        }
        let stat = slot.header.stat?;
        if stat.mtime != mtime || !is_stat_trustworthy(stat.mtime, stat.checked_at) {
            return None;
        }

        let payload = slot.payload.lock().expect("cache slot lock poisoned").take()?;
        payload.into_eval(source_id, path, slot.header.file_len, None, options.symbol_count)
    }

    /// Restores a cached entry by cloning it without reading file text.
    #[cfg(test)]
    pub fn try_hit_fast(
        &self,
        source_id: SourceId,
        path: &str,
        meta: FileMeta,
        options: CacheOptions,
    ) -> Option<SourceEval> {
        let mtime = meta.mtime?;
        let slot = find_slot(&self.loaded, path, options)?;
        if slot.header.file_len != meta.len {
            return None;
        }
        let stat = slot.header.stat?;
        if stat.mtime != mtime || !is_stat_trustworthy(stat.mtime, stat.checked_at) {
            return None;
        }

        let guard = slot.payload.lock().expect("cache slot lock poisoned");
        let payload = guard.as_ref()?.clone();
        drop(guard);

        payload.into_eval(source_id, path, slot.header.file_len, None, options.symbol_count)
    }

    /// Evaluates a file or restores its result from a content-verified cache entry.
    pub fn evaluate_with_text(
        &self,
        file: &SourceFile,
        meta: FileMeta,
        options: CacheOptions,
        evaluate: impl FnOnce() -> Result<SourceEval, Vec<EvalError>>,
    ) -> Result<SourceEval, Vec<EvalError>> {
        self.evaluate_internal(file, meta, options, FileStamp::now(), evaluate)
    }

    /// Returns `true` when staged updates or pruned paths require rewriting `index.bin`.
    pub fn needs_flush(&self, live_paths: Option<&HashSet<&str>>) -> bool {
        let staged = self.staged.lock().expect("cache staged lock poisoned");
        let pruned = live_paths.is_some_and(|live| self.loaded.keys().any(|path| !live.contains(path.as_str())));
        staged.dirty || pruned
    }

    /// Atomically writes updated entries using caller-supplied `SourceEval`s for moved fast-hit entries.
    pub fn flush_with_evals<'a>(
        &self,
        live_paths: Option<&HashSet<&str>>,
        moved_evals: &[(&'a str, CacheOptions, &'a SourceEval)],
    ) {
        let mut staged = self.staged.lock().expect("cache staged lock poisoned");
        let pruned = live_paths.is_some_and(|live| self.loaded.keys().any(|path| !live.contains(path.as_str())));
        if !staged.dirty && !pruned {
            return;
        }

        let mut moved_lookup: HashMap<(&'a str, u32, bool), &'a SourceEval> = HashMap::with_capacity(moved_evals.len());
        for &(path, opts, eval) in moved_evals {
            moved_lookup.insert((path, opts.plan_index as u32, opts.need_facts), eval);
        }

        let staged_map = std::mem::take(&mut staged.entries);
        staged.dirty = false;
        drop(staged);

        let mut eval_refs = Vec::new();
        let mut kept_entries: Vec<(&str, &StoredEntry)> = Vec::new();
        let mut untouched: Vec<(String, StoredEntry)> = Vec::new();

        for (path, slots) in &self.loaded {
            if live_paths.is_some_and(|live| !live.contains(path.as_str())) {
                continue;
            }
            for slot in slots {
                if staged_map.get(path.as_str()).is_some_and(|updates| {
                    updates.iter().any(|u| {
                        u.header.plan_index == slot.header.plan_index && u.header.need_facts == slot.header.need_facts
                    })
                }) {
                    continue;
                }
                if let Some(&eval) = moved_lookup.get(&(path.as_str(), slot.header.plan_index, slot.header.need_facts))
                {
                    eval_refs.push((path.as_str(), slot.header, eval));
                } else if let Some(payload) = slot.payload.lock().expect("cache slot lock poisoned").as_ref().cloned() {
                    untouched.push((
                        path.clone(),
                        StoredEntry {
                            header: slot.header,
                            payload,
                        },
                    ));
                }
            }
        }

        for (path, items) in &staged_map {
            if live_paths.is_some_and(|live| !live.contains(path.as_str())) {
                continue;
            }
            for entry in items {
                kept_entries.push((path.as_str(), entry));
            }
        }
        for (path, entry) in &untouched {
            kept_entries.push((path.as_str(), entry));
        }
        let bytes = codec::encode_index_refs(self.def_digest, self.def_len, &eval_refs, &kept_entries);
        write_index_atomic(&self.root, &bytes);
    }

    /// Atomically writes updated entries to `.spot-cache/index.bin`, pruning paths not in `live_paths`.
    pub fn flush(&self, live_paths: Option<&HashSet<&str>>) {
        self.flush_with_evals(live_paths, &[]);
    }

    #[cfg(test)]
    pub(super) fn evaluate_at(
        &self,
        file: &SourceFile,
        meta: FileMeta,
        options: CacheOptions,
        checked_at: Option<FileStamp>,
        evaluate: impl FnOnce() -> Result<SourceEval, Vec<EvalError>>,
    ) -> Result<SourceEval, Vec<EvalError>> {
        self.evaluate_internal(file, meta, options, checked_at, evaluate)
    }

    fn evaluate_internal(
        &self,
        file: &SourceFile,
        meta: FileMeta,
        options: CacheOptions,
        checked_at: Option<FileStamp>,
        evaluate: impl FnOnce() -> Result<SourceEval, Vec<EvalError>>,
    ) -> Result<SourceEval, Vec<EvalError>> {
        let file_bytes = file.text().as_bytes();
        let file_len = file_bytes.len() as u64;
        let file_digest = hash128(file_bytes);
        let current_stat = (meta.len == file_len)
            .then_some(meta.mtime.zip(checked_at))
            .flatten()
            .map(|(mtime, checked_at)| StatStamp { mtime, checked_at });

        if let Some(slot) = find_slot(&self.loaded, file.path(), options)
            && slot.header.file_len == file_len
            && slot.header.file_digest == file_digest
        {
            let maybe_payload = slot.payload.lock().expect("cache slot lock poisoned").as_ref().cloned();
            if let Some(payload) = maybe_payload {
                let entry = StoredEntry {
                    header: slot.header,
                    payload,
                };
                if let Some(eval) = entry.to_eval(file.id(), file.path(), Some(file.text()), options.symbol_count) {
                    if let Some(stat) = current_stat
                        && needs_stat_refresh(slot.header.stat, stat)
                    {
                        let mut refreshed = entry;
                        refreshed.header.stat = Some(stat);
                        self.stage(file.path(), refreshed);
                    }

                    return Ok(eval);
                }
            }
        }

        let result = evaluate()?;
        let stored = StoredEntry::from_eval(
            options.plan_index as u32,
            options.need_facts,
            file_len,
            file_digest,
            current_stat,
            &result,
        );
        self.stage(file.path(), stored);

        Ok(result)
    }

    fn stage(&self, path: &str, entry: StoredEntry) {
        let mut staged = self.staged.lock().expect("cache staged lock poisoned");
        upsert_entry(&mut staged.entries, path.to_string(), entry);
        staged.dirty = true;
    }
}

/// File size and modification timestamp gathered via filesystem metadata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileMeta {
    /// File length in bytes.
    pub len: u64,
    /// Last modification timestamp when supported by the filesystem.
    pub mtime: Option<FileStamp>,
}

impl FileMeta {
    /// Extracts size and modification timestamp from [`fs::Metadata`].
    pub fn from_metadata(metadata: &fs::Metadata) -> Self {
        Self {
            len: metadata.len(),
            mtime: metadata.modified().ok().and_then(FileStamp::from_system_time),
        }
    }
}

/// Wall-clock timestamp stored at nanosecond resolution (signed seconds from Unix epoch).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileStamp {
    /// Whole seconds relative to the Unix epoch.
    pub secs: i64,
    /// Subsecond nanoseconds in `0..1_000_000_000`.
    pub nanos: u32,
}

impl FileStamp {
    /// Converts a [`SystemTime`] into a signed epoch timestamp.
    pub fn from_system_time(time: SystemTime) -> Option<Self> {
        match time.duration_since(UNIX_EPOCH) {
            Ok(dur) => Some(Self {
                secs: i64::try_from(dur.as_secs()).ok()?,
                nanos: dur.subsec_nanos(),
            }),
            Err(err) => {
                let dur = err.duration();
                let whole = i64::try_from(dur.as_secs()).ok()?;
                let nanos = dur.subsec_nanos();
                if nanos == 0 {
                    Some(Self {
                        secs: whole.checked_neg()?,
                        nanos: 0,
                    })
                } else {
                    Some(Self {
                        secs: whole.checked_neg()?.checked_sub(1)?,
                        nanos: 1_000_000_000 - nanos,
                    })
                }
            }
        }
    }

    /// Returns the current system wall-clock timestamp.
    pub fn now() -> Option<Self> {
        Self::from_system_time(SystemTime::now())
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

/// Two-lane 128-bit digest for fast definition, content, and integrity checks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Digest128 {
    pub(super) lo: u64,
    pub(super) hi: u64,
}

fn find_slot<'a>(
    map: &'a HashMap<String, Vec<LoadedSlot>>,
    path: &str,
    options: CacheOptions,
) -> Option<&'a LoadedSlot> {
    let plan_index = options.plan_index as u32;
    map.get(path)?
        .iter()
        .find(|slot| slot.header.plan_index == plan_index && slot.header.need_facts == options.need_facts)
}

fn upsert_entry(map: &mut EntryMap, path: String, entry: StoredEntry) {
    let bucket = map.entry(path).or_default();
    if let Some(existing) = bucket.iter_mut().find(|item| {
        item.header.plan_index == entry.header.plan_index && item.header.need_facts == entry.header.need_facts
    }) {
        *existing = entry;
    } else {
        bucket.push(entry);
    }
}

fn is_stat_trustworthy(mtime: FileStamp, checked_at: FileStamp) -> bool {
    let Some(safe_secs) = mtime.secs.checked_add(RACY_WINDOW_SECS) else {
        return false;
    };

    (checked_at.secs, checked_at.nanos) >= (safe_secs, mtime.nanos)
}

fn needs_stat_refresh(stored: Option<StatStamp>, current: StatStamp) -> bool {
    match stored {
        None => true,
        Some(stored) => stored.mtime != current.mtime || !is_stat_trustworthy(stored.mtime, stored.checked_at),
    }
}

fn write_index_atomic(root: &Path, bytes: &[u8]) {
    let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = root.join(format!("index.{}.{id}.tmp", std::process::id()));
    let target = root.join(INDEX_FILE);

    let write_res = match fs::write(&tmp, bytes) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            fs::create_dir_all(root).and_then(|()| fs::write(&tmp, bytes))
        }
        Err(err) => Err(err),
    };
    if write_res.is_err() {
        let _ = fs::remove_file(&tmp);
        return;
    }
    if fs::rename(&tmp, &target).is_err() {
        let _ = fs::remove_file(&tmp);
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
