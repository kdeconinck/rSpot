// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lazy per-step indexes for cross-fact `matching`, positional, and `resolve(...)` lookups.
use std::cell::RefCell;
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};

use super::FactInstance;
use crate::{CrossFactQuery, ResolveQuery, Value};

/// Cache key identifying a `(source, fact, right_key_fields)` matching index.
type MatchingCacheKey = (String, String, Vec<String>);

/// Cache key identifying a `(source, fact)` per-file positional index.
type FileCacheKey = (String, String);

/// Cache key identifying a `(source, fact, key_field, value_field)` resolve index.
type ResolveCacheKey = (String, String, String, String);

/// Lazily built lookup indexes valid for a single immutable snapshot of `facts_by_source`.
///
/// Stores indices into each source's `Vec<FactInstance>` so the cache stays free of lifetime parameters.
pub(crate) struct CrossFactCache {
    inner: RefCell<CacheInner>,
}

struct CacheInner {
    matching: HashMap<MatchingCacheKey, HashMap<Vec<String>, Vec<usize>>>,
    by_file: HashMap<FileCacheKey, HashMap<String, Vec<usize>>>,
    resolve: HashMap<ResolveCacheKey, ResolveIndex>,
}

/// Pre-indexed `resolve(...)` lookup data for one `(source, fact, key, value)` tuple.
pub(crate) enum ResolveIndex {
    /// Complete table storing up to two distinct-span entries per key in `(file_path, span.start)` order.
    Ready(HashMap<String, (ResolveEntry, Option<ResolveEntry>)>),

    /// At least one target fact was missing the key or value field; callers fall back to exact error checking.
    HasMissingField,
}

/// Single candidate entry in a [`ResolveIndex`].
pub(crate) struct ResolveEntry {
    index: usize,
    value: String,
}

impl ResolveIndex {
    /// Looks up the first matching replacement for `key`, excluding `current` when `same_kind` is true.
    pub(crate) fn get<'a>(
        &'a self,
        key: &str,
        target_all: &[FactInstance],
        same_kind: bool,
        current: &FactInstance,
    ) -> Option<&'a str> {
        let Self::Ready(entries) = self else {
            return None;
        };
        let (first, second) = entries.get(key)?;

        if same_kind && is_same_fact(&target_all[first.index], current) {
            return second.as_ref().map(|entry| entry.value.as_str());
        }

        Some(first.value.as_str())
    }
}

impl CrossFactCache {
    /// Creates an empty cache with no indexes built yet.
    pub(crate) fn new() -> Self {
        Self {
            inner: RefCell::new(CacheInner {
                matching: HashMap::new(),
                by_file: HashMap::new(),
                resolve: HashMap::new(),
            }),
        }
    }

    /// Drops cached indexes targeting `source` after a field update or derived append mutates it.
    pub(crate) fn invalidate_source(&self, source: &str) {
        let mut inner = self.inner.borrow_mut();
        inner.matching.retain(|(src, _, _), _| src != source);
        inner.by_file.retain(|(src, _), _| src != source);
        inner.resolve.retain(|(src, _, _, _), _| src != source);
    }

    /// Passes the pre-sorted matching bucket indices for `key` to `visitor`, building the index on first use.
    pub(crate) fn with_matching_bucket<R>(
        &self,
        target_all: &[FactInstance],
        query: &CrossFactQuery,
        key: &[String],
        visitor: impl FnOnce(&[usize]) -> R,
    ) -> R {
        let right_fields: Vec<String> = query.on.iter().map(|pair| pair.right.clone()).collect();
        let cache_key = (query.source.clone(), query.fact.clone(), right_fields);

        {
            let mut inner = self.inner.borrow_mut();
            if !inner.matching.contains_key(&cache_key) {
                let built = build_matching_index(target_all, &cache_key.1, &cache_key.2);
                inner.matching.insert(cache_key.clone(), built);
            }
        }

        let inner = self.inner.borrow();
        let bucket = inner
            .matching
            .get(&cache_key)
            .and_then(|map| map.get(key))
            .map_or(&[][..], Vec::as_slice);

        visitor(bucket)
    }

    /// Passes the same-file candidate indices for `file_path` to `visitor`, building the index on first use.
    pub(crate) fn with_file_bucket<R>(
        &self,
        target_all: &[FactInstance],
        query: &CrossFactQuery,
        file_path: &str,
        visitor: impl FnOnce(&[usize]) -> R,
    ) -> R {
        let cache_key = (query.source.clone(), query.fact.clone());

        {
            let mut inner = self.inner.borrow_mut();
            if !inner.by_file.contains_key(&cache_key) {
                let built = build_file_index(target_all, &cache_key.1);
                inner.by_file.insert(cache_key.clone(), built);
            }
        }

        let inner = self.inner.borrow();
        let bucket = inner
            .by_file
            .get(&cache_key)
            .and_then(|map| map.get(file_path))
            .map_or(&[][..], Vec::as_slice);

        visitor(bucket)
    }

    /// Passes the cached [`ResolveIndex`] for `query` to `visitor`, building it on first use.
    pub(crate) fn with_resolve_index<R>(
        &self,
        facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
        query: &ResolveQuery,
        visitor: impl FnOnce(&ResolveIndex) -> R,
    ) -> R {
        let cache_key = (
            query.source.clone(),
            query.fact.clone(),
            query.key.clone(),
            query.value.clone(),
        );
        self.ensure_resolve_index(&cache_key, facts_by_source, query);
        let inner = self.inner.borrow();
        let index = inner.resolve.get(&cache_key).expect("resolve index was just inserted");
        visitor(index)
    }

    fn ensure_resolve_index(
        &self,
        cache_key: &ResolveCacheKey,
        facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
        query: &ResolveQuery,
    ) {
        let mut inner = self.inner.borrow_mut();
        if inner.resolve.contains_key(cache_key) {
            return;
        }
        let built = facts_by_source.get(&query.source).map_or_else(
            || ResolveIndex::Ready(HashMap::new()),
            |target_all| build_resolve_index(target_all, &query.fact, &query.key, &query.value),
        );
        inner.resolve.insert(cache_key.clone(), built);
    }
}

/// Returns whether two fact instances represent the same source location.
pub(crate) fn is_same_fact(a: &FactInstance, b: &FactInstance) -> bool {
    a.file_path == b.file_path && a.span == b.span
}

/// Converts a runtime [`Value`] to its stringified join/resolve key representation.
pub(crate) fn value_to_key(val: Value) -> String {
    match val {
        Value::Str(text) | Value::IntText(text) => text,
        Value::Int(num) => num.to_string(),
        Value::Bool(flag) => flag.to_string(),
    }
}

fn build_matching_index(
    target_all: &[FactInstance],
    fact_name: &str,
    right_fields: &[String],
) -> HashMap<Vec<String>, Vec<usize>> {
    let mut index: HashMap<Vec<String>, Vec<usize>> = HashMap::new();

    for (idx, cand) in target_all.iter().enumerate() {
        if cand.fact_name != fact_name {
            continue;
        }
        let Some(key) = extract_right_key(cand, right_fields) else {
            continue;
        };

        index.entry(key).or_default().push(idx);
    }

    for bucket in index.values_mut() {
        bucket.sort_by(|&a, &b| {
            target_all[a]
                .file_path
                .cmp(&target_all[b].file_path)
                .then_with(|| target_all[a].span.start.cmp(&target_all[b].span.start))
        });
    }

    index
}

fn extract_right_key(cand: &FactInstance, right_fields: &[String]) -> Option<Vec<String>> {
    let mut key = Vec::with_capacity(right_fields.len());

    for field in right_fields {
        let val = cand.get(field)?;
        key.push(value_to_key(val));
    }

    Some(key)
}

fn build_file_index(target_all: &[FactInstance], fact_name: &str) -> HashMap<String, Vec<usize>> {
    let mut by_file: HashMap<String, Vec<usize>> = HashMap::new();

    for (idx, cand) in target_all.iter().enumerate() {
        if cand.fact_name != fact_name {
            continue;
        }

        by_file.entry(cand.file_path.to_string()).or_default().push(idx);
    }

    // Sort by span start so `SameLine` and `Adjacent` preserve deterministic order on ties.
    for bucket in by_file.values_mut() {
        bucket.sort_by_key(|&idx| target_all[idx].span.start);
    }

    by_file
}

fn build_resolve_index(
    target_all: &[FactInstance],
    fact_name: &str,
    key_field: &str,
    value_field: &str,
) -> ResolveIndex {
    let mut candidates: Vec<usize> = target_all
        .iter()
        .enumerate()
        .filter(|(_, cand)| cand.fact_name == fact_name)
        .map(|(idx, _)| idx)
        .collect();
    candidates.sort_by(|&a, &b| {
        target_all[a]
            .file_path
            .cmp(&target_all[b].file_path)
            .then_with(|| target_all[a].span.start.cmp(&target_all[b].span.start))
    });

    let mut entries: HashMap<String, (ResolveEntry, Option<ResolveEntry>)> = HashMap::new();

    for idx in candidates {
        let cand = &target_all[idx];
        let Some(key_val) = cand.get(key_field) else {
            return ResolveIndex::HasMissingField;
        };
        let Some(value_val) = cand.get(value_field) else {
            return ResolveIndex::HasMissingField;
        };

        let key = value_to_key(key_val);
        let entry = ResolveEntry {
            index: idx,
            value: value_to_key(value_val),
        };
        insert_resolve_entry(&mut entries, key, entry, target_all, cand);
    }

    ResolveIndex::Ready(entries)
}

fn insert_resolve_entry(
    entries: &mut HashMap<String, (ResolveEntry, Option<ResolveEntry>)>,
    key: String,
    entry: ResolveEntry,
    target_all: &[FactInstance],
    cand: &FactInstance,
) {
    match entries.entry(key) {
        Entry::Vacant(slot) => {
            slot.insert((entry, None));
        }
        Entry::Occupied(mut slot) => {
            let (first, second) = slot.get_mut();
            if second.is_none() && !is_same_fact(&target_all[first.index], cand) {
                *second = Some(entry);
            }
        }
    }
}
