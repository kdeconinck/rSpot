// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! End-to-end integration tests for the `rspot test` CLI command.
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempFile {
    path: PathBuf,
}

impl TempFile {
    fn new(name: &str, content: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("rspot_test_cli_{name}_{}_{id}.rspot", std::process::id()));

        fs::write(&path, content).unwrap();

        Self { path }
    }

    fn run_test(&self) -> Output {
        Command::new(env!("CARGO_BIN_EXE_rspot"))
            .args(["test", "--no-color"])
            .arg(&self.path)
            .output()
            .unwrap()
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

const PASSING_DEF: &str = r#"
source txt from "**/*.txt" {
  warn NO_TODO forbid "TODO" message "Remove TODO."
}

test "Flags TODO" on txt """
  ok
  TODO
""" expect NO_TODO at 2

test "Clean input" on txt """
  all good
""" expect none
"#;

const FAILING_DEF: &str = r#"
source txt from "**/*.txt" {
  warn NO_TODO forbid "TODO" message "Remove TODO."
}

test "Wrong line" on txt """
  ok
  TODO
""" expect NO_TODO at 1
"#;

#[test]
fn test_all_passing_exits_with_success() {
    // Arrange.
    let file = TempFile::new("pass_exit", PASSING_DEF);

    // Act.
    let output = file.run_test();

    // Assert.
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn test_all_passing_prints_pass_row() {
    // Arrange.
    let file = TempFile::new("pass_row", PASSING_DEF);

    // Act.
    let output = file.run_test();

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(stdout.contains("[PASS]: Flags TODO"));
}

#[test]
fn test_all_passing_prints_summary_with_timing() {
    // Arrange.
    let file = TempFile::new("pass_summary", PASSING_DEF);

    // Act.
    let output = file.run_test();

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(stdout.contains("Tests: 2 passed, 0 failed - Finished in "));
}

#[test]
fn test_failing_expectation_exits_with_failure() {
    // Arrange.
    let file = TempFile::new("fail_exit", FAILING_DEF);

    // Act.
    let output = file.run_test();

    // Assert.
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn test_failing_expectation_reports_fail_diff() {
    // Arrange.
    let file = TempFile::new("fail_diff", FAILING_DEF);

    // Act.
    let output = file.run_test();

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(stdout.contains("[FAIL]: Wrong line - Expected 'NO_TODO' at line 1, got line(s) [2]."));
}

#[test]
fn test_multi_file_join_passing_exits_with_success() {
    // Arrange.
    let def = r#"
source AppSettings from "**/appsettings.json" {
  fact Settings match "{"
}

source DevAppSettings from "**/appsettings.Development.json" {
  fact DevSettings match "{"
}

warn MISSING_DEV
  require AppSettings.Settings matching DevAppSettings.DevSettings on (file.dir)
  message "Missing dev settings in '{file.dir}'."

test "Flags missing dev settings" {
  file "svc/appsettings.json" = """
    {}
  """;
  expect MISSING_DEV at 1
}
"#;
    let file = TempFile::new("multi_pass", def);

    // Act.
    let output = file.run_test();

    // Assert.
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn test_single_file_on_second_source_block_passes() {
    // Arrange.
    let def = r#"
source First from "*.first" {
  warn R1 forbid "aaa" message "a"
}

source Second from "*.second" {
  warn R2 forbid "bbb" message "b"
}

test "Matches second source block" on Second """
  bbb
""" expect R2 at 1
"#;
    let file = TempFile::new("second_source", def);

    // Act.
    let output = file.run_test();

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(output.status.code() == Some(0) && stdout.contains("[PASS]: Matches second source block"));
}
