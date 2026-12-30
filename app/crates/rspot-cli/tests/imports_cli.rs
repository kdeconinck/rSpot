// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! End-to-end definition composition across CLI commands and cached analysis.
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct Workspace(PathBuf);

impl Workspace {
    fn new() -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("rspot_import_cli_{}_{id}", std::process::id()));

        fs::create_dir_all(&root).unwrap();

        Self(root)
    }

    fn write(&self, name: &str, content: &str) {
        let path = self.0.join(name);

        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn run(&self, command: &str, target: Option<&str>, flags: &[&str]) -> Output {
        let mut process = Command::new(env!("CARGO_BIN_EXE_rspot"));

        process
            .args([command, "--no-color"])
            .args(flags)
            .arg(self.0.join("rules.rspot"));

        if let Some(target) = target {
            process.arg(self.0.join(target));
        }

        process.current_dir(&self.0).output().unwrap()
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn imported_suite() -> Workspace {
    let ws = Workspace::new();

    ws.write(
        "rules.rspot",
        r#"import "defs/shared.rspot"
test "root test" on Txt """clean""" expect none"#,
    );

    ws.write(
        "defs/shared.rspot",
        r#"source Txt from "**/*.txt" {
  fact Item match "TODO"
  warn NO_TODO forbid "TODO" message "Remove TODO."
}
test "imported test" on Txt """TODO""" expect NO_TODO at 1"#,
    );
    ws.write("data/input.txt", "TODO");
    ws
}

#[test]
fn analyze_imported_rule_reports_finding() {
    // Arrange.
    let ws = imported_suite();

    // Act.
    let output = ws.run("analyze", Some("data"), &[]);

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(stdout.contains("[Warn] NO_TODO (1)") && stdout.contains(" - Remove TODO."));
}

#[test]
fn debug_commands_imported_source_exits_with_success() {
    // Arrange.
    let ws = imported_suite();
    let commands = ["tokenize", "parse", "inspect"];

    // Act.
    let codes = commands.map(|command| ws.run(command, Some("data/input.txt"), &[]).status.code());

    // Assert.
    assert_eq!(codes, [Some(0), Some(0), Some(0)]);
}

#[test]
fn test_imported_and_local_blocks_reports_two_passes() {
    // Arrange.
    let ws = imported_suite();

    // Act.
    let output = ws.run("test", None, &[]);

    // Assert.
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("Tests: 2 passed, 0 failed")
    );
}

#[test]
fn analyze_imported_join_resolves_later_source() {
    // Arrange.
    let ws = Workspace::new();
    ws.write("rules.rspot", "import \"left.rspot\" import \"right.rspot\"");
    ws.write(
        "left.rspot",
        r#"source Left from "**/*.left" { fact Item match "item" name:ident }
warn MISSING require Left.Item matching Right.Item on (name) message "Missing {name}.""#,
    );

    ws.write(
        "right.rspot",
        r#"source Right from "**/*.right" { fact Item match "item" name:ident }"#,
    );
    ws.write("data/a.left", "item example");

    // Act.
    let output = ws.run("analyze", Some("data"), &[]);

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(stdout.contains("[Warn] MISSING (1)") && stdout.contains(" - Missing example."));
}

#[test]
fn test_imported_multi_file_block_executes_join() {
    // Arrange.
    let ws = Workspace::new();
    ws.write("rules.rspot", "import \"shared.rspot\"");
    ws.write(
        "shared.rspot",
        r#"source Left from "**/*.left" { fact Item match "item" name:ident }
source Right from "**/*.right" { fact Item match "item" name:ident }
warn MISSING require Left.Item matching Right.Item on (name) message "Missing {name}."
test "missing companion" { file "a.left" = """item example"""; expect MISSING at 1 }"#,
    );

    // Act.
    let output = ws.run("test", None, &[]);

    // Assert.
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("Tests: 1 passed, 0 failed")
    );
}

#[test]
fn analyze_warm_cache_import_change_reports_new_rule() {
    // Arrange.
    let ws = imported_suite();
    ws.run("analyze", Some("data"), &[]);
    ws.write(
        "defs/shared.rspot",
        r#"source Txt from "**/*.txt" {
  error CHANGED forbid "TODO" message "Changed rule."
}"#,
    );

    // Act.
    let output = ws.run("analyze", Some("data"), &[]);

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(stdout.contains("[Error] CHANGED (1)") && stdout.contains(" - Changed rule."));
}

#[test]
fn analyze_import_cycle_exits_with_failure() {
    // Arrange.
    let ws = Workspace::new();

    ws.write("rules.rspot", "import \"rules.rspot\"");

    // Act.
    let output = ws.run("analyze", Some("."), &["--format", "json"]);

    // Assert.
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn analyze_missing_import_reports_declaration_location() {
    // Arrange.
    let ws = Workspace::new();

    ws.write("rules.rspot", "\nimport \"missing.rspot\"");

    // Act.
    let output = ws.run("analyze", Some("."), &["--format", "json"]);

    // Assert.
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("rules.rspot@2:8 - Cannot read")
    );
}
