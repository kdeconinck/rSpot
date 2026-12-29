// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Unit tests for baseline serialization, validation, and filtering.
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

use rspot_core::{Diagnostic, Interner, Severity, SourceTable, Span};

use super::codec::{decode, encode};
use super::{Baseline, BaselineEntry};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn make_diag(
    sources: &SourceTable,
    interner: &mut Interner,
    path: &str,
    needle: &str,
    occurrence: usize,
    rule: &str,
    message: &str,
) -> Diagnostic {
    let file = sources.iter().find(|file| file.path() == path).unwrap();
    let (start, _) = file.text().match_indices(needle).nth(occurrence).unwrap();
    let end = start + needle.len();

    Diagnostic {
        rule_id: interner.intern(rule),
        severity: Severity::Error,
        location: Some(rspot_core::DiagnosticLocation {
            source: file.id(),
            span: Span::new(start as u32, end as u32),
        }),
        message: message.to_string(),
        why: None,
        fix: None,
    }
}

#[test]
fn from_diagnostics_aggregates_duplicate_findings_and_sorts_entries() {
    // Arrange.
    let mut sources = SourceTable::new();

    sources.add("b.cs", "TODO\nTODO\n");
    sources.add("a.cs", "FIXME\n");
    let mut interner = Interner::new();
    let diagnostics = vec![
        make_diag(&sources, &mut interner, "b.cs", "TODO", 0, "NO_TODO", "Remove TODO."),
        make_diag(&sources, &mut interner, "b.cs", "TODO", 1, "NO_TODO", "Remove TODO."),
        make_diag(&sources, &mut interner, "a.cs", "FIXME", 0, "NO_FIXME", "Remove FIXME."),
    ];

    // Act.
    let baseline = Baseline::from_diagnostics(&diagnostics, &sources, &interner);

    // Assert.
    assert_eq!(baseline.entries.len(), 2);
    assert_eq!(baseline.entries[0].path, "a.cs");
    assert_eq!(baseline.entries[0].count, 1);
    assert_eq!(baseline.entries[1].path, "b.cs");
    assert_eq!(baseline.entries[1].count, 2);
}

#[test]
fn filter_diagnostics_survives_shifted_lines_and_crlf() {
    // Arrange.
    let mut orig_sources = SourceTable::new();

    orig_sources.add("a.cs", "TODO\n");
    let mut interner = Interner::new();
    let orig = vec![make_diag(
        &orig_sources,
        &mut interner,
        "a.cs",
        "TODO",
        0,
        "NO_TODO",
        "Remove TODO.",
    )];
    let baseline = Baseline::from_diagnostics(&orig, &orig_sources, &interner);

    let mut moved_sources = SourceTable::new();

    moved_sources.add("a.cs", "line1\r\nline2\r\n  TODO\r\n");
    let mut moved = vec![make_diag(
        &moved_sources,
        &mut interner,
        "a.cs",
        "TODO",
        0,
        "NO_TODO",
        "Remove TODO.",
    )];

    // Act.
    let removed = baseline.filter_diagnostics(&mut moved, &moved_sources, &interner);

    // Assert.
    assert_eq!(removed, 1);
    assert!(moved.is_empty());
}

#[test]
fn filter_diagnostics_reports_extra_duplicate_beyond_baseline_count() {
    // Arrange.
    let mut sources = SourceTable::new();

    sources.add("a.cs", "TODO\nTODO\nTODO\n");
    let mut interner = Interner::new();
    let initial = vec![
        make_diag(&sources, &mut interner, "a.cs", "TODO", 0, "NO_TODO", "Remove TODO."),
        make_diag(&sources, &mut interner, "a.cs", "TODO", 1, "NO_TODO", "Remove TODO."),
    ];

    let baseline = Baseline::from_diagnostics(&initial, &sources, &interner);
    let mut current = vec![
        make_diag(&sources, &mut interner, "a.cs", "TODO", 0, "NO_TODO", "Remove TODO."),
        make_diag(&sources, &mut interner, "a.cs", "TODO", 1, "NO_TODO", "Remove TODO."),
        make_diag(&sources, &mut interner, "a.cs", "TODO", 2, "NO_TODO", "Remove TODO."),
    ];

    // Act.
    let removed = baseline.filter_diagnostics(&mut current, &sources, &interner);

    // Assert.
    assert_eq!(removed, 2);
    assert_eq!(current.len(), 1);
    let loc = current[0].location.unwrap();

    assert_eq!(sources.get(loc.source).position(loc.span.start).line, 3);
}

#[test]
fn codec_roundtrip_preserves_entries_and_escaped_paths() {
    // Arrange.
    let baseline = Baseline {
        entries: vec![BaselineEntry {
            rule_id: "NO_TODO".to_string(),
            path: "dir/with \"quotes\"\\name.cs".to_string(),
            fingerprint: "0123456789abcdef".to_string(),
            count: 3,
        }],
    };

    // Act.
    let decoded = decode(&encode(&baseline)).unwrap();

    // Assert.
    assert_eq!(decoded, baseline);
}

#[test]
fn decode_empty_entries_array_succeeds() {
    // Arrange.
    let raw = r#"{ "version": 1, "entries": [] }"#;

    // Act.
    let decoded = decode(raw).unwrap();

    // Assert.
    assert!(decoded.entries.is_empty());
}

#[test]
fn decode_unsupported_version_returns_error() {
    // Arrange.
    let raw = r#"{ "version": 2, "entries": [] }"#;

    // Act.
    let err = decode(raw).unwrap_err();

    // Assert.
    assert_eq!(err, "Unsupported baseline version 2. Expected 1.");
}

#[test]
fn decode_zero_count_returns_error() {
    // Arrange.
    let raw = r#"{
  "version": 1,
  "entries": [
    { "ruleId": "R", "path": "a.cs", "fingerprint": "abc", "count": 0 }
  ]
}"#;

    // Act.
    let err = decode(raw).unwrap_err();

    // Assert.
    assert_eq!(err, "Invalid baseline entry count 0. Expected >= 1.");
}

#[test]
fn save_and_load_creates_parent_directories_and_roundtrips() {
    // Arrange.
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("rspot_baseline_test_{}_{id}", std::process::id()));
    let path = root.join("nested/baseline.json");
    let baseline = Baseline {
        entries: vec![BaselineEntry {
            rule_id: "R".to_string(),
            path: "a.cs".to_string(),
            fingerprint: "0000000000000001".to_string(),
            count: 1,
        }],
    };

    // Act.
    baseline.save(&path).unwrap();
    let loaded = Baseline::load(&path).unwrap();
    let _ = fs::remove_dir_all(&root);

    // Assert.
    assert_eq!(loaded, baseline);
}
