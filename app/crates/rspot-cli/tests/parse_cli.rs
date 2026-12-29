// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! End-to-end integration tests for the `rspot parse` CLI command.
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
        let root = std::env::temp_dir().join(format!("rspot_parse_{name}_{}_{id}", std::process::id()));

        fs::create_dir_all(&root).unwrap();

        Self { root }
    }

    fn write(&self, relative: &str, content: &str) -> PathBuf {
        let path = self.root.join(relative);

        fs::write(&path, content).unwrap();

        path
    }

    fn run_parse(&self, def_relative: &str, file_relative: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_rspot"))
            .args(["parse", "--no-color"])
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
fn parse_matching_rule_with_skip_prints_tree_and_counts() {
    // Arrange.
    let ws = TempWorkspace::new("tree");

    ws.write(
        "rules.rspot",
        r#"
source js from "**/*.js" {
  warn NO_CALL forbid "fn" "(" ... ")" message "Avoid fn."
  warn NO_ARG  forbid "bad" message "Avoid bad."
}
"#,
    );
    ws.write("app.js", "fn(bad, x)");

    // Act.
    let output = ws.run_parse("rules.rspot", "app.js");

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(
        output.status.code() == Some(0)
            && stdout.contains("NO_CALL")
            && stdout.contains("├── ")
            && stdout.contains("└── ")
            && stdout.contains("skip (1 token(s))")
            && stdout.contains("2 match(es), 1 token(s) skipped")
    );
}

#[test]
fn parse_clean_file_reports_zero_matches() {
    // Arrange.
    let ws = TempWorkspace::new("clean");
    ws.write(
        "rules.rspot",
        r#"source txt from "*.txt" { warn R forbid "TODO" message "m" }"#,
    );
    ws.write("notes.txt", "all good");

    // Act.
    let output = ws.run_parse("rules.rspot", "notes.txt");

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(output.status.code() == Some(0) && stdout.contains("0 match(es), 0 token(s) skipped, 1 unknown span(s)."));
}

#[test]
fn parse_missing_target_file_exits_with_failure() {
    // Arrange.
    let ws = TempWorkspace::new("missing");
    ws.write("rules.rspot", r#"source txt from "*.txt" {}"#);

    // Act.
    let output = ws.run_parse("rules.rspot", "missing.txt");

    // Assert.
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn parse_matches_second_source_block_by_file_glob() {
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
    let output = ws.run_parse("rules.rspot", "item.second");

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(output.status.code() == Some(0) && stdout.contains("R2") && stdout.contains("1 match(es)"));
}
