// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Unit tests for playground bundle construction, import rewriting, and limits.
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use rspot_core::{Diagnostic, DiagnosticLocation, Severity, SourceTable, Span};

use super::build_playground_bundles;
use crate::definition::{LoadedDefinition, load_definition};

struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("rspot_pg_bundle_{label}_{}_{id}", std::process::id()));

        std::fs::create_dir_all(&root).unwrap();

        Self(root)
    }

    fn write(&self, rel: &str, text: &str) -> std::path::PathBuf {
        let full = self.0.join(rel);

        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }

        std::fs::write(&full, text).unwrap();

        full
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn diag(loaded: &LoadedDefinition, rule: &str, source: rspot_core::SourceId) -> Diagnostic {
    let rule_id = loaded
        .suite
        .plans
        .iter()
        .flat_map(|p| {
            p.rules
                .iter()
                .map(|r| r.id)
                .chain(p.fact_rules.iter().map(|r| r.id))
                .chain(p.unique_rules.iter().map(|r| r.id))
        })
        .chain(loaded.suite.joins.iter().map(|r| r.id))
        .chain(loaded.suite.groups.iter().map(|r| r.id))
        .chain(loaded.suite.queries.iter().map(|r| r.id))
        .chain(loaded.suite.require_any.iter().map(|r| r.id))
        .find(|&id| loaded.suite.interner.resolve(id) == rule)
        .unwrap();

    Diagnostic {
        rule_id,
        severity: Severity::Error,
        location: Some(DiagnosticLocation {
            source,
            span: Span::new(0, 1),
        }),
        message: "msg".into(),
        why: None,
        fix: None,
    }
}

#[test]
fn build_single_file_rule_includes_only_flagged_source_file() {
    // Arrange.
    let dir = TempDir::new("single_file");
    let def = dir.write(
        "rules.rspot",
        r#"source js from "*.js" { error NO_EVAL forbid "eval" message "m" }"#,
    );

    let loaded = load_definition(&def).unwrap();
    let mut sources = SourceTable::new();
    let flagged = sources.add("bad.js", "eval()");

    sources.add("clean.js", "const x = 1;");
    let diagnostics = [diag(&loaded, "NO_EVAL", flagged)];

    // Act.
    let bundles = build_playground_bundles(&loaded, &diagnostics, &sources, None);
    let bundle = &bundles.rules["NO_EVAL"];

    // Assert.
    let files: Vec<&str> = bundle.files.iter().map(|f| f.path.as_str()).collect();

    assert_eq!(files, vec!["bad.js"]);
    assert!(!bundle.cross_file);
}

#[test]
fn build_imported_suite_keeps_relevant_folders_and_omits_unrelated_files() {
    // Arrange.
    let dir = TempDir::new("imports");

    dir.write("common/helpers.rspot", "define is_bad(x) = x == \"eval\"");
    dir.write(
        "policies/security.rspot",
        concat!(
            "import \"../common/helpers.rspot\"\n",
            "source js from \"*.js\" { error NO_EVAL forbid x:\"eval\" where is_bad(x) message \"m\" }",
        ),
    );

    dir.write(
        "policies/style.rspot",
        "source txt from \"*.txt\" { warn NO_TODO forbid \"TODO\" message \"m\" }",
    );

    let root = dir.write(
        "rules.rspot",
        "import \"policies/security.rspot\"\nimport \"policies/style.rspot\"\n",
    );

    let loaded = load_definition(&root).unwrap();
    let mut sources = SourceTable::new();
    let bad = sources.add("app.js", "eval()");
    let diagnostics = [diag(&loaded, "NO_EVAL", bad)];

    // Act.
    let bundles = build_playground_bundles(&loaded, &diagnostics, &sources, None);
    let defs = &bundles.rules["NO_EVAL"].definitions;
    let paths: Vec<&str> = defs.iter().map(|d| d.path.as_str()).collect();
    let files: Vec<&str> = bundles.rules["NO_EVAL"].files.iter().map(|f| f.path.as_str()).collect();

    // Assert.
    assert_eq!(
        paths,
        vec!["rules.rspot", "common/helpers.rspot", "policies/security.rspot"]
    );

    assert_eq!(bundles.blobs[defs[0].id], "import \"policies/security.rspot\"\n");
    assert_eq!(files, vec!["app.js"]);
}

#[test]
fn build_sibling_dependency_adds_needed_file_to_entry_shim() {
    // Arrange.
    let dir = TempDir::new("sibling_dep");

    dir.write("common/helpers.rspot", "define is_bad(x) = x == \"eval\"");
    dir.write(
        "policies/security.rspot",
        "source js from \"*.js\" { error NO_EVAL forbid x:\"eval\" where is_bad(x) message \"m\" }",
    );

    dir.write(
        "policies/style.rspot",
        "source txt from \"*.txt\" { warn NO_TODO forbid \"TODO\" message \"m\" }",
    );

    let root = dir.write(
        "rules.rspot",
        "import \"common/helpers.rspot\"\nimport \"policies/security.rspot\"\nimport \"policies/style.rspot\"\n",
    );

    let loaded = load_definition(&root).unwrap();
    let mut sources = SourceTable::new();
    let bad = sources.add("app.js", "eval()");
    let diagnostics = [diag(&loaded, "NO_EVAL", bad)];

    // Act.
    let bundles = build_playground_bundles(&loaded, &diagnostics, &sources, None);
    let defs = &bundles.rules["NO_EVAL"].definitions;
    let paths: Vec<&str> = defs.iter().map(|d| d.path.as_str()).collect();

    // Assert.
    assert_eq!(
        paths,
        vec!["rules.rspot", "common/helpers.rspot", "policies/security.rspot"]
    );

    assert_eq!(
        bundles.blobs[defs[0].id],
        "import \"policies/security.rspot\"\nimport \"common/helpers.rspot\"\n"
    );
}

#[test]
fn build_cross_file_join_includes_companion_source_files() {
    // Arrange.
    let dir = TempDir::new("join");
    let def = dir.write(
        "rules.rspot",
        r#"source api from "*.api" {
  fact Route match "route" name:ident
}
source doc from "*.doc" {
  fact Doc match "doc" name:ident
}
error MISSING_DOC require api.Route matching doc.Doc on (name) message "Missing doc."
"#,
    );

    let loaded = load_definition(&def).unwrap();
    let mut sources = SourceTable::new();
    let api = sources.add("users.api", "route users");

    sources.add("other.doc", "doc orders");
    sources.add("unrelated.txt", "hello");
    let diagnostics = [diag(&loaded, "MISSING_DOC", api)];

    // Act.
    let bundles = build_playground_bundles(&loaded, &diagnostics, &sources, None);
    let files: Vec<&str> = bundles.rules["MISSING_DOC"]
        .files
        .iter()
        .map(|f| f.path.as_str())
        .collect();

    // Assert.
    assert_eq!(files, vec!["users.api", "other.doc"]);
    assert!(bundles.rules["MISSING_DOC"].cross_file);
}

#[test]
fn build_empty_cached_file_reads_content_from_target_dir() {
    // Arrange.
    let dir = TempDir::new("warm_cache");
    let def = dir.write(
        "rules.rspot",
        r#"source api from "*.api" { fact Route match "route" name:ident }
source doc from "*.doc" { fact Doc match "doc" name:ident }
error MISSING_DOC require api.Route matching doc.Doc on (name) message "m"
"#,
    );

    dir.write("users.api", "route users");
    dir.write("orders.doc", "doc orders");
    let loaded = load_definition(&def).unwrap();
    let mut sources = SourceTable::new();
    let api = sources.add("users.api", "route users");

    sources.add("orders.doc", "");
    let diagnostics = [diag(&loaded, "MISSING_DOC", api)];

    // Act.
    let bundles = build_playground_bundles(&loaded, &diagnostics, &sources, Some(Path::new(&dir.0)));
    let doc_entry = bundles.rules["MISSING_DOC"]
        .files
        .iter()
        .find(|f| f.path == "orders.doc")
        .unwrap();

    // Assert.
    assert_eq!(bundles.blobs[doc_entry.id], "doc orders");
}

#[test]
fn build_over_entry_limit_prioritizes_flagged_file_and_records_omitted() {
    // Arrange.
    let dir = TempDir::new("limit");
    let def = dir.write(
        "rules.rspot",
        r#"source txt from "*.txt" {
  fact Item match name:ident
  error DUP unique Item by (name) message "dup"
}"#,
    );

    let loaded = load_definition(&def).unwrap();
    let mut sources = SourceTable::new();

    for idx in 0..105 {
        sources.add(format!("f{idx:03}.txt"), "dup");
    }

    let flagged = rspot_core::SourceId(104);
    let diagnostics = [diag(&loaded, "DUP", flagged)];

    // Act.
    let bundles = build_playground_bundles(&loaded, &diagnostics, &sources, None);
    let bundle = &bundles.rules["DUP"];

    // Assert.
    assert_eq!(bundle.files.len(), 99);
    assert_eq!(bundle.files[0].path, "f104.txt");
    assert_eq!(bundle.omitted, 6);
}
