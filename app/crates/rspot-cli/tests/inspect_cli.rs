// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! End-to-end integration tests for the `rspot inspect` CLI command.
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempWorkspace {
    root: PathBuf,
}

impl TempWorkspace {
    fn new(name: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("rspot_inspect_{name}_{}_{id}", std::process::id()));

        fs::create_dir_all(&root).unwrap();

        Self { root }
    }

    fn write(&self, relative: &str, content: &str) -> PathBuf {
        let path = self.root.join(relative);

        fs::write(&path, content).unwrap();

        path
    }

    fn run_inspect(&self, def_relative: &str, file_relative: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_rspot"))
            .args(["inspect", "--no-color"])
            .arg(self.root.join(def_relative))
            .arg(self.root.join(file_relative))
            .output()
            .unwrap()
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn inspect_facts_prints_tree_with_fields_and_computed_values() {
    // Arrange.
    let ws = TempWorkspace::new("facts");

    ws.write(
        "rules.rspot",
        r#"
source cs from "**/*.cs" {
  ignore strings "\""
  fact Route match verb:("MapGet" | "MapPost") "(" route:str ")" chain:("." ident "(" str ")")* {
    clean_route = route.unquote()
    has_tag = chain contains ".tag("
  }
}
"#,
    );
    ws.write("Routes.cs", "MapGet(\"/users\").tag(\"Users\");");

    // Act.
    let output = ws.run_inspect("rules.rspot", "Routes.cs");

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(
        output.status.code() == Some(0)
            && stdout.contains("Route ")
            && stdout.contains("├── ")
            && stdout.contains("clean_route: \"/users\" (computed)")
            && stdout.contains("has_tag: true (computed)")
            && stdout.contains("1 fact(s).")
    );
}

#[test]
fn inspect_missing_target_file_exits_with_failure() {
    // Arrange.
    let ws = TempWorkspace::new("missing");
    ws.write("rules.rspot", r#"source cs from "*.cs" {}"#);

    // Act.
    let output = ws.run_inspect("rules.rspot", "missing.cs");

    // Assert.
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn inspect_matches_second_source_block_by_file_glob() {
    // Arrange.
    let ws = TempWorkspace::new("second_source");
    ws.write(
        "rules.rspot",
        r#"
source first from "**/*.first" {
  fact A match name:ident
}
source second from "**/*.second" {
  fact B match "key" ":" val:ident
}
"#,
    );
    ws.write("item.second", "key: value");

    // Act.
    let output = ws.run_inspect("rules.rspot", "item.second");

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(output.status.code() == Some(0) && stdout.contains("B ") && stdout.contains("1 fact(s)."));
}
