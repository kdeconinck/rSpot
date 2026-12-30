// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! End-to-end bundled preset expansion across analysis, tests, and inspection commands.
use std::path::PathBuf;
use std::process::{Command, Output};

fn run(command: &str) -> Output {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../examples/presets-demo");
    let mut process = Command::new(env!("CARGO_BIN_EXE_rspot"));

    process.args([command, "--no-color"]).arg(dir.join("rules.rspot"));
    match command {
        "test" => {}
        "analyze" => {
            process.arg(&dir).arg("--no-cache");
        }
        _ => {
            process.arg(dir.join("sample.json"));
        }
    }

    process.output().unwrap()
}

#[test]
fn test_bundled_presets_passes_inline_tests() {
    // Arrange.
    let command = "test";

    // Act.
    let output = run(command);

    // Assert.
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("Tests: 5 passed, 0 failed")
    );
}

#[test]
fn analyze_bundled_json_preset_reports_member() {
    // Arrange.
    let command = "analyze";

    // Act.
    let output = run(command);

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(stdout.contains("JSON_MEMBER (") && stdout.contains(" - Review this JSON member."));
}

#[test]
fn tokenize_bundled_json_preset_shows_expanded_tokens() {
    // Arrange.
    let command = "tokenize";

    // Act.
    let output = run(command);

    // Assert.
    assert!(String::from_utf8(output.stdout).unwrap().contains("enabled"));
}

#[test]
fn parse_bundled_json_preset_shows_rule_match() {
    // Arrange.
    let command = "parse";

    // Act.
    let output = run(command);

    // Assert.
    assert!(String::from_utf8(output.stdout).unwrap().contains("JSON_MEMBER"));
}

#[test]
fn inspect_bundled_json_preset_shows_extracted_fact() {
    // Arrange.
    let command = "inspect";

    // Act.
    let output = run(command);

    // Assert.
    assert!(String::from_utf8(output.stdout).unwrap().contains("Member"));
}
