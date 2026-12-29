// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Behavioral tests for persistent cache hits, invalidation, and recoverable failures.
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use rspot_core::{Diagnostic, FactInstance, Severity, SourceEval, SourceFile, SourceTable, Span, Symbol, Value};

use super::{AnalysisCache, CacheOptions};

static COUNTER: AtomicUsize = AtomicUsize::new(0);
const OPTIONS: CacheOptions = CacheOptions {
    plan_index: 0,
    need_facts: true,
    symbol_count: 1,
};

struct Workspace(PathBuf);

impl Workspace {
    fn new() -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        Self(std::env::temp_dir().join(format!("rspot_cache_{}_{id}", std::process::id())))
    }

    fn entry(&self) -> PathBuf {
        fs::read_dir(self.0.join(".spot-cache"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path()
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
            fields: BTreeMap::from([
                ("text".into(), Value::Str("a\0b\n\"é".into())),
                ("int_text".into(), Value::IntText("007".into())),
                ("number".into(), Value::Int(i64::MIN)),
                ("flag".into(), Value::Bool(true)),
            ]),
        }],
    }
}

#[test]
fn evaluate_missing_entry_runs_analysis() {
    // Arrange.
    let workspace = Workspace::new();
    let cache = AnalysisCache::new(&workspace.0, "definition");
    let sources = sources("src/a.txt", "a");
    let file = sources.iter().next().unwrap();

    // Act.
    let actual = cache.evaluate(file, OPTIONS, || Ok(result(file))).unwrap();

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
    cache.evaluate(file, OPTIONS, || Ok(result(file))).unwrap();
    let mut current = sources("earlier.txt", "");
    current.add("src/a.txt", "a");
    let file = current.iter().nth(1).unwrap();
    let reopened = AnalysisCache::new(&workspace.0, "definition");

    // Act.
    let actual = reopened
        .evaluate(file, OPTIONS, || panic!("expected a cache hit"))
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
    cache
        .evaluate(original.iter().next().unwrap(), OPTIONS, || Ok(SourceEval::default()))
        .unwrap();
    let cache = AnalysisCache::new(&workspace.0, definition);
    let current = sources(path, text);
    let file = current.iter().next().unwrap();

    // Act.
    let actual = cache.evaluate(file, options, || Ok(result(file))).unwrap();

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
fn evaluate_corrupt_entry_runs_analysis() {
    // Arrange.
    let workspace = Workspace::new();
    let cache = AnalysisCache::new(&workspace.0, "definition");
    let sources = sources("a.txt", "a");
    let file = sources.iter().next().unwrap();
    cache.evaluate(file, OPTIONS, || Ok(SourceEval::default())).unwrap();
    fs::write(workspace.entry(), b"broken").unwrap();

    // Act.
    let actual = cache.evaluate(file, OPTIONS, || Ok(result(file))).unwrap();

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

    // Act.
    let actual = cache.evaluate(file, OPTIONS, || Ok(result(file))).unwrap();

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
    let _ = cache.evaluate(file, OPTIONS, || Err(Vec::new()));

    // Act.
    let actual = cache.evaluate(file, OPTIONS, || Ok(result(file))).unwrap();

    // Assert.
    assert_eq!(actual.diagnostics, result(file).diagnostics);
}
