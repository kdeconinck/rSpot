// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! End-to-end integration tests for the `rspot tokenize` CLI command.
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
        let root = std::env::temp_dir().join(format!("rspot_tokenize_{name}_{}_{id}", std::process::id()));

        fs::create_dir_all(&root).unwrap();

        Self { root }
    }

    fn write(&self, relative: &str, content: &str) -> PathBuf {
        let path = self.root.join(relative);

        fs::write(&path, content).unwrap();

        path
    }

    fn run_tokenize(&self, def_relative: &str, file_relative: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_rspot"))
            .args(["tokenize", "--no-color"])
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
fn tokenize_mixed_tokens_and_unknown_prints_aligned_table() {
    // Arrange.
    let ws = TempWorkspace::new("table");

    ws.write(
        "rules.rspot",
        r#"
source txt from "**/*.txt" {
  ignore comments "//"
  warn NO_TODO forbid "TODO" message "Remove TODO."
}
"#,
    );
    ws.write("sample.txt", "ok // skip\nTODO");

    // Act.
    let output = ws.run_tokenize("rules.rspot", "sample.txt");

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(
        output.status.code() == Some(0)
            && stdout.contains("token(\"TODO\")")
            && stdout.contains("unknown")
            && stdout.contains("1 token(s), 2 unknown span(s).")
    );
}

#[test]
fn tokenize_source_without_rules_exits_with_success() {
    // Arrange.
    let ws = TempWorkspace::new("no_rules");
    ws.write(
        "rules.rspot",
        r#"
source cs from "**/*.cs" {
  ignore comments "//"
}
"#,
    );
    ws.write("app.cs", "// comment\nvar x = 1;");

    // Act.
    let output = ws.run_tokenize("rules.rspot", "app.cs");

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(output.status.code() == Some(0) && stdout.contains("0 token(s), 1 unknown span(s)."));
}

#[test]
fn tokenize_missing_target_file_exits_with_failure() {
    // Arrange.
    let ws = TempWorkspace::new("missing");

    ws.write("rules.rspot", r#"source txt from "*.txt" {}"#);

    // Act.
    let output = ws.run_tokenize("rules.rspot", "missing.txt");

    // Assert.
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn tokenize_matches_second_source_block_by_file_glob() {
    // Arrange.
    let ws = TempWorkspace::new("second_source");

    ws.write(
        "rules.rspot",
        r#"
source first from "**/*.first" {
  warn R1 forbid "aaa" message "a"
}
source second from "**/*.second" {
  warn R2 forbid "bbb" message "b"
}
"#,
    );

    ws.write("item.second", "bbb");

    // Act.
    let output = ws.run_tokenize("rules.rspot", "item.second");

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(output.status.code() == Some(0) && stdout.contains("token(\"bbb\")") && stdout.contains("1 token(s)"));
}
