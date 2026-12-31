// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! CLI dispatch checks for consistent terminal output alignment.
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};

use rspot_cmd::CommandIo;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("rspot_alignment_{}_{id}", std::process::id()));

        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("app.txt"), "TODO").unwrap();
        fs::write(
            root.join("rules.rspot"),
            concat!(
                "source Text from \"**/*.txt\" {\n",
                "  fact Todo match \"TODO\"\n",
                "  warn NO_TODO forbid \"TODO\" message \"Remove TODO.\"\n",
                "}\n",
                "test \"flags todo\" on Text \"\"\"TODO\"\"\" expect NO_TODO at 1\n",
            ),
        )
        .unwrap();

        Self { root }
    }

    fn args(&self, command: &str) -> Vec<String> {
        let mut args = vec![command.to_string(), self.root.join("rules.rspot").display().to_string()];

        match command {
            "analyze" => args.push(self.root.display().to_string()),
            "tokenize" | "parse" | "inspect" => args.push(self.root.join("app.txt").display().to_string()),
            _ => {}
        }

        args
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn run(args: &[String], color: bool) -> (ExitCode, String, String) {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let code = super::run(
        args,
        &mut CommandIo {
            stdout: &mut stdout,
            stderr: &mut stderr,
            color,
        },
    );

    (
        code,
        String::from_utf8(stdout).unwrap(),
        String::from_utf8(stderr).unwrap(),
    )
}

#[test]
fn run_colored_commands_aligns_content_below_banner() {
    // Arrange.
    let fixture = Fixture::new();

    for command in ["plan", "test", "tokenize", "parse", "inspect"] {
        // Act.
        let (code, stdout, stderr) = run(&fixture.args(command), true);
        let (_, content) = stdout.split_once("Any language. Your rules.\x1b[0m\n\n").unwrap();
        let lines: Vec<_> = content.lines().filter(|line| !line.is_empty()).collect();

        // Assert.
        assert!(
            code == ExitCode::SUCCESS
                && stderr.is_empty()
                && !lines.is_empty()
                && lines[0].starts_with("  ")
                && !lines[0].starts_with("   ")
                && lines.iter().all(|line| line.starts_with("  ")),
            "{command}: {stdout:?} {stderr:?}"
        );
    }
}

#[test]
fn run_colored_analyze_places_summary_at_top_level() {
    // Arrange.
    let fixture = Fixture::new();

    // Act.
    let (code, stdout, stderr) = run(&fixture.args("analyze"), true);
    let (_, content) = stdout.split_once("Any language. Your rules.\x1b[0m\n\n").unwrap();
    let lines: Vec<_> = content.lines().filter(|line| !line.is_empty()).collect();
    let (summary, findings) = lines.split_last().unwrap();

    // Assert.
    assert!(
        code == ExitCode::SUCCESS
            && stderr.is_empty()
            && !findings.is_empty()
            && findings[0].starts_with("  ")
            && !findings[0].starts_with("   ")
            && findings.iter().all(|line| line.starts_with("  "))
            && !summary.starts_with(' ')
            && summary.contains("Summary"),
        "{stdout:?} {stderr:?}"
    );
}

#[test]
fn run_colored_help_indents_usage_once() {
    // Arrange.
    let args = vec!["--help".to_string()];

    // Act.
    let (_, stdout, _) = run(&args, true);

    // Assert.
    assert!(stdout.contains("\n  \x1b[1;36mUsage:"));
}

#[test]
fn run_colored_error_indents_stderr() {
    // Arrange.
    let args = vec!["unknown".to_string()];

    // Act.
    let (_, _, stderr) = run(&args, true);

    // Assert.
    assert!(
        stderr
            .lines()
            .filter(|line| !line.is_empty())
            .all(|line| line.starts_with("  "))
    );
}

#[test]
fn run_plain_help_preserves_unindented_usage() {
    // Arrange.
    let args = vec!["--help".to_string()];

    // Act.
    let (_, stdout, _) = run(&args, false);

    // Assert.
    assert!(stdout.contains("\nUsage: rspot"));
}

#[test]
fn run_machine_output_preserves_json_without_banner_or_indentation() {
    // Arrange.
    let fixture = Fixture::new();
    let mut args = fixture.args("analyze");

    args.extend(["--format".to_string(), "json".to_string()]);

    // Act.
    let (_, stdout, _) = run(&args, true);

    // Assert.
    assert!(stdout.starts_with("{\n") && !stdout.contains("Any language."));
}
