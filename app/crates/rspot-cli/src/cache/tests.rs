// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Behavioral tests for single-file persistent cache hits, invalidation, pruning, and recoverable failures.
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use rspot_core::{Diagnostic, FactInstance, Severity, SourceEval, SourceFile, SourceTable, Span, Symbol, Value};

use super::{AnalysisCache, CacheOptions, FileMeta, FileStamp};

static COUNTER: AtomicUsize = AtomicUsize::new(0);
const OPTIONS: CacheOptions = CacheOptions {
    plan_index: 0,
    need_facts: true,
    symbol_count: 1,
};

const OLD_MTIME: FileStamp = FileStamp { secs: 100, nanos: 500 };
const SAFE_CHECKED_AT: FileStamp = FileStamp { secs: 102, nanos: 500 };
const RACY_CHECKED_AT: FileStamp = FileStamp { secs: 101, nanos: 500 };

fn file_meta(len: u64, mtime: Option<FileStamp>) -> FileMeta {
    FileMeta { len, mtime }
}

struct Workspace(PathBuf);

impl Workspace {
    fn new() -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);

        Self(std::env::temp_dir().join(format!("rspot_cache_{}_{id}", std::process::id())))
    }

    fn entries(&self) -> Vec<PathBuf> {
        fs::read_dir(self.0.join(".spot-cache"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect()
    }

    fn index_path(&self) -> PathBuf {
        self.0.join(".spot-cache").join("index.bin")
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn sources(path: &str, text: &str) -> SourceTable {
    let mut sources = SourceTable::new();

    sources.add(path, text);

    sources
}

fn result(file: &SourceFile) -> SourceEval {
    SourceEval {
        diagnostics: vec![Diagnostic {
            rule_id: Symbol(0),
            severity: Severity::Warn,
            location: Some(rspot_core::DiagnosticLocation {
                source: file.id(),
                span: Span { start: 0, end: 1 },
            }),
            message: "Unicode: é\nmessage".into(),
            why: Some("".into()),
            fix: None,
        }],
        facts: vec![FactInstance {
            fact_name: "Item".into(),
            source_id: file.id(),
            file_path: file.path().into(),
            file_dir: file.dir().into(),
            file_name: file.name().into(),
            file_ext: file.ext().into(),
            line: 1,
            end_line: 1,
            span: Span { start: 0, end: 1 },
            fields: vec![
                ("flag".into(), Value::Bool(true)),
                ("int_text".into(), Value::IntText("007".into())),
                ("number".into(), Value::Int(i64::MIN)),
                ("text".into(), Value::Str("a\0b\n\"é".into())),
            ],
        }],
    }
}

#[test]
fn try_hit_fast_matching_stat_outside_racy_window_restores_result() {
    // Arrange.
    let workspace = Workspace::new();
    let cache = AnalysisCache::new(&workspace.0, "definition");
    let original = sources("src/a.txt", "a");
    let file = original.iter().next().unwrap();
    let meta = file_meta(file.text().len() as u64, Some(OLD_MTIME));

    cache
        .evaluate_at(file, meta, OPTIONS, Some(SAFE_CHECKED_AT), || Ok(result(file)))
        .unwrap();

    cache.flush(None);
    let mut current = sources("earlier.txt", "");

    current.add("src/a.txt", "a");
    let current_file = current.iter().nth(1).unwrap();
    let reopened = AnalysisCache::new(&workspace.0, "definition");

    // Act.
    let actual = reopened
        .try_hit_fast(current_file.id(), current_file.path(), meta, OPTIONS)
        .unwrap();

    // Assert.
    let expected = result(current_file);

    assert_eq!(
        (actual.diagnostics, actual.facts),
        (expected.diagnostics, expected.facts)
    );
}

#[test]
fn try_hit_fast_racy_clean_timestamp_returns_none() {
    // Arrange.
    let workspace = Workspace::new();
    let cache = AnalysisCache::new(&workspace.0, "definition");
    let original = sources("src/a.txt", "a");
    let file = original.iter().next().unwrap();
    let meta = file_meta(file.text().len() as u64, Some(OLD_MTIME));

    cache
        .evaluate_at(file, meta, OPTIONS, Some(RACY_CHECKED_AT), || Ok(result(file)))
        .unwrap();

    cache.flush(None);
    let reopened = AnalysisCache::new(&workspace.0, "definition");

    // Act.
    let actual = reopened.try_hit_fast(file.id(), file.path(), meta, OPTIONS);

    // Assert.
    assert!(actual.is_none());
}

#[test]
fn try_hit_fast_changed_mtime_returns_none() {
    // Arrange.
    let workspace = Workspace::new();
    let cache = AnalysisCache::new(&workspace.0, "definition");
    let original = sources("src/a.txt", "a");
    let file = original.iter().next().unwrap();
    let meta = file_meta(file.text().len() as u64, Some(OLD_MTIME));

    cache
        .evaluate_at(file, meta, OPTIONS, Some(SAFE_CHECKED_AT), || Ok(result(file)))
        .unwrap();

    cache.flush(None);
    let reopened = AnalysisCache::new(&workspace.0, "definition");
    let changed = file_meta(file.text().len() as u64, Some(FileStamp { secs: 101, nanos: 0 }));

    // Act.
    let actual = reopened.try_hit_fast(file.id(), file.path(), changed, OPTIONS);

    // Assert.
    assert!(actual.is_none());
}

#[test]
fn try_hit_fast_changed_size_returns_none() {
    // Arrange.
    let workspace = Workspace::new();
    let cache = AnalysisCache::new(&workspace.0, "definition");
    let original = sources("src/a.txt", "a");
    let file = original.iter().next().unwrap();
    let meta = file_meta(file.text().len() as u64, Some(OLD_MTIME));

    cache
        .evaluate_at(file, meta, OPTIONS, Some(SAFE_CHECKED_AT), || Ok(result(file)))
        .unwrap();

    cache.flush(None);
    let reopened = AnalysisCache::new(&workspace.0, "definition");
    let changed = file_meta(2, Some(OLD_MTIME));

    // Act.
    let actual = reopened.try_hit_fast(file.id(), file.path(), changed, OPTIONS);

    // Assert.
    assert!(actual.is_none());
}

#[test]
fn try_hit_fast_missing_mtime_returns_none() {
    // Arrange.
    let workspace = Workspace::new();
    let cache = AnalysisCache::new(&workspace.0, "definition");
    let original = sources("src/a.txt", "a");
    let file = original.iter().next().unwrap();
    let meta = file_meta(file.text().len() as u64, Some(OLD_MTIME));

    cache
        .evaluate_at(file, meta, OPTIONS, Some(SAFE_CHECKED_AT), || Ok(result(file)))
        .unwrap();

    cache.flush(None);
    let reopened = AnalysisCache::new(&workspace.0, "definition");
    let missing_mtime = file_meta(file.text().len() as u64, None);

    // Act.
    let actual = reopened.try_hit_fast(file.id(), file.path(), missing_mtime, OPTIONS);

    // Assert.
    assert!(actual.is_none());
}

#[test]
fn evaluate_at_content_hit_refreshes_stat_for_fast_path() {
    // Arrange.
    let workspace = Workspace::new();
    let cache = AnalysisCache::new(&workspace.0, "definition");
    let original = sources("src/a.txt", "a");
    let file = original.iter().next().unwrap();
    let meta = file_meta(file.text().len() as u64, Some(OLD_MTIME));

    cache
        .evaluate_at(file, meta, OPTIONS, Some(RACY_CHECKED_AT), || Ok(result(file)))
        .unwrap();

    cache.flush(None);
    let second = AnalysisCache::new(&workspace.0, "definition");

    second
        .evaluate_at(file, meta, OPTIONS, Some(SAFE_CHECKED_AT), || {
            panic!("expected a content-hash hit")
        })
        .unwrap();

    second.flush(None);
    let third = AnalysisCache::new(&workspace.0, "definition");

    // Act.
    let actual = third.try_hit_fast(file.id(), file.path(), meta, OPTIONS);

    // Assert.
    assert!(actual.is_some());
}

#[test]
fn flush_multiple_files_writes_single_index_file() {
    // Arrange.
    let workspace = Workspace::new();
    let cache = AnalysisCache::new(&workspace.0, "definition");
    let mut table = sources("a.txt", "a");

    table.add("b.txt", "b");
    let meta = file_meta(1, Some(OLD_MTIME));

    for file in table.iter() {
        cache
            .evaluate_at(file, meta, OPTIONS, Some(SAFE_CHECKED_AT), || Ok(result(file)))
            .unwrap();
    }

    // Act.
    cache.flush(None);

    // Assert.
    assert_eq!(workspace.entries(), vec![workspace.index_path()]);
}

#[test]
fn flush_prunes_paths_absent_from_live_set() {
    // Arrange.
    let workspace = Workspace::new();
    let cache = AnalysisCache::new(&workspace.0, "definition");
    let mut table = sources("keep.txt", "a");

    table.add("drop.txt", "b");
    let meta = file_meta(1, Some(OLD_MTIME));

    for file in table.iter() {
        cache
            .evaluate_at(file, meta, OPTIONS, Some(SAFE_CHECKED_AT), || Ok(result(file)))
            .unwrap();
    }

    cache.flush(None);
    let live = HashSet::from(["keep.txt"]);
    let reopened = AnalysisCache::new(&workspace.0, "definition");

    // Act.
    reopened.flush(Some(&live));
    let final_cache = AnalysisCache::new(&workspace.0, "definition");

    // Assert.
    assert!(
        final_cache
            .try_hit_fast(table.iter().next().unwrap().id(), "keep.txt", meta, OPTIONS)
            .is_some()
            && final_cache
                .try_hit_fast(table.iter().nth(1).unwrap().id(), "drop.txt", meta, OPTIONS)
                .is_none()
    );
}

#[test]
fn try_take_fast_with_flush_preserves_moved_entries_across_reopen() {
    // Arrange.
    let workspace = Workspace::new();
    let cache = AnalysisCache::new(&workspace.0, "definition");
    let mut table = sources("keep.txt", "a");

    table.add("drop.txt", "b");
    let meta = file_meta(1, Some(OLD_MTIME));

    for file in table.iter() {
        cache
            .evaluate_at(file, meta, OPTIONS, Some(SAFE_CHECKED_AT), || Ok(result(file)))
            .unwrap();
    }

    cache.flush(None);
    let reopened = AnalysisCache::new(&workspace.0, "definition");
    let keep_file = table.iter().next().unwrap();
    let moved = reopened
        .try_take_fast(keep_file.id(), "keep.txt", meta, OPTIONS)
        .unwrap();

    let live = HashSet::from(["keep.txt"]);

    // Act.
    reopened.flush_with_evals(Some(&live), &[("keep.txt", OPTIONS, &moved)]);
    let final_cache = AnalysisCache::new(&workspace.0, "definition");
    let restored = final_cache
        .try_take_fast(keep_file.id(), "keep.txt", meta, OPTIONS)
        .unwrap();

    // Assert.
    let expected = result(keep_file);

    assert_eq!(
        (restored.diagnostics, restored.facts),
        (expected.diagnostics, expected.facts)
    );
}

#[test]
fn evaluate_missing_entry_runs_analysis() {
    // Arrange.
    let workspace = Workspace::new();
    let cache = AnalysisCache::new(&workspace.0, "definition");
    let sources = sources("src/a.txt", "a");
    let file = sources.iter().next().unwrap();
    let meta = file_meta(file.text().len() as u64, Some(OLD_MTIME));

    // Act.
    let actual = cache
        .evaluate_with_text(file, meta, OPTIONS, || Ok(result(file)))
        .unwrap();

    // Assert.
    assert_eq!(actual.diagnostics, result(file).diagnostics);
}

#[test]
fn evaluate_existing_entry_restores_diagnostics_and_facts_with_current_source_id() {
    // Arrange.
    let workspace = Workspace::new();
    let cache = AnalysisCache::new(&workspace.0, "definition");
    let original = sources("src/a.txt", "a");
    let file = original.iter().next().unwrap();
    let meta = file_meta(file.text().len() as u64, Some(OLD_MTIME));

    cache
        .evaluate_with_text(file, meta, OPTIONS, || Ok(result(file)))
        .unwrap();

    cache.flush(None);
    let mut current = sources("earlier.txt", "");

    current.add("src/a.txt", "a");
    let file = current.iter().nth(1).unwrap();
    let reopened = AnalysisCache::new(&workspace.0, "definition");

    // Act.
    let actual = reopened
        .evaluate_with_text(file, meta, OPTIONS, || panic!("expected a cache hit"))
        .unwrap();

    // Assert.
    let expected = result(file);

    assert_eq!(
        (actual.diagnostics, actual.facts),
        (expected.diagnostics, expected.facts)
    );
}

fn assert_miss(definition: &str, path: &str, text: &str, options: CacheOptions) {
    // Arrange.
    let workspace = Workspace::new();
    let cache = AnalysisCache::new(&workspace.0, "definition");
    let original = sources("a.txt", "a");
    let orig_meta = file_meta(1, Some(OLD_MTIME));

    cache
        .evaluate_with_text(original.iter().next().unwrap(), orig_meta, OPTIONS, || {
            Ok(SourceEval::default())
        })
        .unwrap();

    cache.flush(None);
    let cache = AnalysisCache::new(&workspace.0, definition);
    let current = sources(path, text);
    let file = current.iter().next().unwrap();
    let meta = file_meta(file.text().len() as u64, Some(OLD_MTIME));

    // Act.
    let actual = cache
        .evaluate_with_text(file, meta, options, || Ok(result(file)))
        .unwrap();

    // Assert.
    assert_eq!(actual.diagnostics, result(file).diagnostics);
}

#[test]
fn evaluate_changed_definition_runs_analysis() {
    assert_miss("updated", "a.txt", "a", OPTIONS);
}

#[test]
fn evaluate_changed_file_content_runs_analysis() {
    assert_miss("definition", "a.txt", "b", OPTIONS);
}

#[test]
fn evaluate_changed_file_path_runs_analysis() {
    assert_miss("definition", "b.txt", "a", OPTIONS);
}

#[test]
fn evaluate_different_plan_runs_analysis() {
    assert_miss(
        "definition",
        "a.txt",
        "a",
        CacheOptions {
            plan_index: 1,
            ..OPTIONS
        },
    );
}

#[test]
fn evaluate_changed_fact_requirement_runs_analysis() {
    assert_miss(
        "definition",
        "a.txt",
        "a",
        CacheOptions {
            need_facts: false,
            ..OPTIONS
        },
    );
}

#[test]
fn evaluate_corrupt_index_runs_analysis() {
    // Arrange.
    let workspace = Workspace::new();
    let cache = AnalysisCache::new(&workspace.0, "definition");
    let sources = sources("a.txt", "a");
    let file = sources.iter().next().unwrap();
    let meta = file_meta(file.text().len() as u64, Some(OLD_MTIME));

    cache
        .evaluate_with_text(file, meta, OPTIONS, || Ok(SourceEval::default()))
        .unwrap();

    cache.flush(None);
    fs::write(workspace.index_path(), b"broken").unwrap();
    let reopened = AnalysisCache::new(&workspace.0, "definition");

    // Act.
    let actual = reopened
        .evaluate_with_text(file, meta, OPTIONS, || Ok(result(file)))
        .unwrap();

    // Assert.
    assert_eq!(actual.diagnostics, result(file).diagnostics);
}

#[test]
fn evaluate_unwritable_cache_returns_analysis() {
    // Arrange.
    let workspace = Workspace::new();

    fs::create_dir_all(&workspace.0).unwrap();
    fs::write(workspace.0.join(".spot-cache"), "blocked").unwrap();
    let cache = AnalysisCache::new(&workspace.0, "definition");
    let sources = sources("a.txt", "a");
    let file = sources.iter().next().unwrap();
    let meta = file_meta(file.text().len() as u64, Some(OLD_MTIME));

    // Act.
    let actual = cache
        .evaluate_with_text(file, meta, OPTIONS, || Ok(result(file)))
        .unwrap();

    cache.flush(None);

    // Assert.
    assert_eq!(actual.diagnostics, result(file).diagnostics);
}

#[test]
fn evaluate_failed_analysis_does_not_cache_errors() {
    // Arrange.
    let workspace = Workspace::new();
    let cache = AnalysisCache::new(&workspace.0, "definition");
    let sources = sources("a.txt", "a");
    let file = sources.iter().next().unwrap();
    let meta = file_meta(file.text().len() as u64, Some(OLD_MTIME));
    let _ = cache.evaluate_with_text(file, meta, OPTIONS, || Err(Vec::new()));

    cache.flush(None);
    let reopened = AnalysisCache::new(&workspace.0, "definition");

    // Act.
    let actual = reopened
        .evaluate_with_text(file, meta, OPTIONS, || Ok(result(file)))
        .unwrap();

    // Assert.
    assert_eq!(actual.diagnostics, result(file).diagnostics);
}

#[test]
fn evaluate_roundtrips_diagnostic_fix_edit() {
    // Arrange.
    let workspace = Workspace::new();
    let cache = AnalysisCache::new(&workspace.0, "definition");
    let sources = sources("a.txt", "old");
    let file = sources.iter().next().unwrap();
    let meta = file_meta(file.text().len() as u64, Some(OLD_MTIME));
    let expected_fix = rspot_core::TextEdit {
        span: Span::new(0, 3),
        replacement: "new".into(),
    };

    let eval = SourceEval {
        diagnostics: vec![Diagnostic {
            rule_id: Symbol(0),
            severity: Severity::Warn,
            location: Some(rspot_core::DiagnosticLocation {
                source: file.id(),
                span: Span::new(0, 3),
            }),
            message: "Replace old.".into(),
            why: None,
            fix: Some(expected_fix.clone()),
        }],
        facts: Vec::new(),
    };

    let _ = cache.evaluate_with_text(file, meta, OPTIONS, || Ok(eval)).unwrap();

    cache.flush(None);
    let reopened = AnalysisCache::new(&workspace.0, "definition");

    // Act.
    let actual = reopened
        .evaluate_with_text(file, meta, OPTIONS, || panic!("expected cache hit"))
        .unwrap();

    // Assert.
    assert_eq!(actual.diagnostics[0].fix, Some(expected_fix));
}
