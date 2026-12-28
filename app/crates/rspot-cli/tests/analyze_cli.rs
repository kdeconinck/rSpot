// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! End-to-end integration tests for the `rspot analyze` CLI command.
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
        let root = std::env::temp_dir().join(format!("rspot_cli_{name}_{}_{id}", std::process::id()));
        fs::create_dir_all(&root).unwrap();

        Self { root }
    }

    fn write(&self, relative: &str, content: &str) -> PathBuf {
        let path = self.root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }

        fs::write(&path, content).unwrap();

        path
    }

    fn run_analyze(&self, def_relative: &str) -> Output {
        let def_path = self.root.join(def_relative);

        Command::new(env!("CARGO_BIN_EXE_rspot"))
            .args(["analyze", "--no-color"])
            .arg(def_path)
            .arg(&self.root)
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
fn analyze_error_rule_exits_with_failure() {
    // Arrange.
    let ws = TempWorkspace::new("err_exit");
    ws.write(
        "rules.rspot",
        r#"source txt from "**/*.txt" { error NO_TODO forbid "TODO" message "Remove TODO." }"#,
    );

    ws.write("notes/todo.txt", "ok\n  TODO");

    // Act.
    let output = ws.run_analyze("rules.rspot");

    // Assert.
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn analyze_error_rule_reports_finding_line() {
    // Arrange.
    let ws = TempWorkspace::new("err_out");
    ws.write(
        "rules.rspot",
        r#"source txt from "**/*.txt" { error NO_TODO forbid "TODO" message "Remove TODO." }"#,
    );

    ws.write("notes/todo.txt", "ok\n  TODO");

    // Act.
    let output = ws.run_analyze("rules.rspot");

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(stdout.contains("notes/todo.txt (1)\n\n  [Error] 2:3 NO_TODO - Remove TODO."));
}

#[test]
fn analyze_warn_only_rule_exits_with_success() {
    // Arrange.
    let ws = TempWorkspace::new("warn_exit");
    ws.write(
        "rules.rspot",
        r#"source txt from "**/*.txt" { warn NO_TODO forbid "TODO" message "Remove TODO." }"#,
    );

    ws.write("notes/todo.txt", "TODO");

    // Act.
    let output = ws.run_analyze("rules.rspot");

    // Assert.
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn analyze_no_matches_reports_zero_findings() {
    // Arrange.
    let ws = TempWorkspace::new("clean");
    ws.write(
        "rules.rspot",
        r#"source txt from "**/*.txt" { error NO_TODO forbid "TODO" message "Remove TODO." }"#,
    );

    ws.write("notes/clean.txt", "all good");

    // Act.
    let output = ws.run_analyze("rules.rspot");

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(stdout.contains("Analyzed 1 file(s): 0 error(s), 0 warning(s), 0 info - Analysis took "));
}

#[test]
fn analyze_ignores_non_matching_extension() {
    // Arrange.
    let ws = TempWorkspace::new("ext_filter");
    ws.write(
        "rules.rspot",
        r#"source txt from "**/*.txt" { error NO_TODO forbid "TODO" message "Remove TODO." }"#,
    );

    ws.write("notes/todo.md", "TODO");

    // Act.
    let output = ws.run_analyze("rules.rspot");

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(stdout.contains("Analyzed 0 file(s): 0 error(s), 0 warning(s), 0 info - Analysis took "));
}

#[test]
fn analyze_invalid_definition_reports_line_and_column() {
    // Arrange.
    let ws = TempWorkspace::new("bad_def");
    ws.write(
        "rules.rspot",
        "source txt from \"*.txt\" {\n  urgent R forbid \"x\" message \"m\"\n}",
    );

    // Act.
    let output = ws.run_analyze("rules.rspot");

    // Assert.
    let stderr = String::from_utf8(output.stderr).unwrap();

    assert!(stderr.contains("rules.rspot@2:3 - "));
}

#[test]
fn analyze_multiple_from_and_excluding_filters_target_files() {
    // Arrange.
    let ws = TempWorkspace::new("from_excluding");
    ws.write(
        "rules.rspot",
        concat!(
            r#"source notes from "**/*.txt", "**/*.md" excluding "**/generated/**" "#,
            r#"{ error NO_TODO forbid "TODO" message "Remove TODO." }"#,
        ),
    );
    ws.write("docs/notes.txt", "TODO");
    ws.write("docs/readme.md", "clean");
    ws.write("src/generated/skip.txt", "TODO");
    ws.write("src/other.rs", "TODO");

    // Act.
    let output = ws.run_analyze("rules.rspot");

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(stdout.contains("Analyzed 2 file(s): 1 error(s), 0 warning(s), 0 info - Analysis took "));
}

#[test]
fn analyze_multi_source_join_reports_missing_companion_file() {
    // Arrange.
    let ws = TempWorkspace::new("multi_source_join");
    ws.write(
        "rules.rspot",
        concat!(
            "source AppSettings from \"**/appsettings.json\" { fact Settings match braces }\n",
            "source DevAppSettings from \"**/appsettings.Development.json\" { fact DevSettings match braces }\n",
            "warn MISSING_DEV require AppSettings.Settings matching DevAppSettings.DevSettings on (file.dir) ",
            "message \"Missing dev settings in '{file.dir}'.\"",
        ),
    );
    ws.write("svc-a/appsettings.json", "{}");
    ws.write("svc-a/appsettings.Development.json", "{}");
    ws.write("svc-b/appsettings.json", "{}");

    // Act.
    let output = ws.run_analyze("rules.rspot");

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(
        stdout.contains("svc-b/appsettings.json (1)\n\n  [Warn] 1:1 MISSING_DEV - Missing dev settings in 'svc-b'.")
    );
}

#[test]
fn analyze_multi_source_join_counts_all_matching_files() {
    // Arrange.
    let ws = TempWorkspace::new("multi_source_count");
    ws.write(
        "rules.rspot",
        concat!(
            "source AppSettings from \"**/appsettings.json\" { fact Settings match braces }\n",
            "source DevAppSettings from \"**/appsettings.Development.json\" { fact DevSettings match braces }\n",
            "warn MISSING_DEV require AppSettings.Settings matching DevAppSettings.DevSettings on (file.dir) ",
            "message \"Missing dev settings in '{file.dir}'.\"",
        ),
    );
    ws.write("svc-a/appsettings.json", "{}");
    ws.write("svc-a/appsettings.Development.json", "{}");
    ws.write("svc-b/appsettings.json", "{}");

    // Act.
    let output = ws.run_analyze("rules.rspot");

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(stdout.contains("Analyzed 3 file(s): 0 error(s), 1 warning(s), 0 info - Analysis took "));
}

#[test]
fn analyze_group_by_diagnostic_groups_findings_under_rule_header() {
    // Arrange.
    let ws = TempWorkspace::new("group_by_diag");
    ws.write(
        "rules.rspot",
        r#"
source txt from "**/*.txt" {
  warn NO_TODO forbid "TODO" message "Remove TODO."
}
"#,
    );
    ws.write("a.txt", "TODO");
    ws.write("b.txt", "TODO");

    // Act.
    let output = Command::new(env!("CARGO_BIN_EXE_rspot"))
        .args(["analyze", "--no-color", "--group-by", "diagnostic"])
        .arg(ws.root.join("rules.rspot"))
        .arg(&ws.root)
        .output()
        .unwrap();

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(stdout.contains("[Warn] NO_TODO (2)\n\n  a.txt@1:1 - Remove TODO.\n  b.txt@1:1 - Remove TODO."));
}

#[test]
fn analyze_invalid_group_by_exits_with_failure() {
    // Arrange.
    let ws = TempWorkspace::new("bad_group_by");
    ws.write("rules.rspot", r#"source txt from "*.txt" {}"#);

    // Act.
    let output = Command::new(env!("CARGO_BIN_EXE_rspot"))
        .args(["analyze", "--no-color", "--group-by", "invalid"])
        .arg(ws.root.join("rules.rspot"))
        .arg(&ws.root)
        .output()
        .unwrap();

    // Assert.
    let stderr = String::from_utf8(output.stderr).unwrap();

    assert!(output.status.code() == Some(1) && stderr.contains("Invalid value for '--group-by': 'invalid'."));
}

#[test]
fn analyze_many_files_produces_deterministic_sorted_output() {
    // Arrange.
    let ws = TempWorkspace::new("parallel_det");
    ws.write(
        "rules.rspot",
        r#"
source txt from "**/*.txt" {
  fact Item match "item" name:str
  warn NO_TODO forbid "TODO" message "Remove TODO."
  error DUP_ITEM unique Item by (name) message "Duplicate '{name}'."
}
"#,
    );
    for idx in 0..32 {
        let name = if idx % 8 == 0 {
            "shared".to_string()
        } else {
            format!("item_{idx:02}")
        };
        let todo = if idx % 2 == 0 { "\nTODO" } else { "" };
        ws.write(&format!("sub_{}/f_{idx:02}.txt", idx % 4), &format!("item \"{name}\"{todo}"));
    }

    // Act.
    let first = String::from_utf8(ws.run_analyze("rules.rspot").stdout).unwrap();
    let second = String::from_utf8(ws.run_analyze("rules.rspot").stdout).unwrap();
    let first_body = first.split(" - Analysis took ").next().unwrap();
    let second_body = second.split(" - Analysis took ").next().unwrap();

    // Assert.
    assert_eq!(first_body, second_body);
}
