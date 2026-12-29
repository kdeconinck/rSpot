// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! End-to-end validation tests for the Phase 53 JSON config suite example.
use std::path::PathBuf;
use std::process::Command;

fn suite_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("..")
        .join("examples")
        .join("json-config-suite")
}

#[test]
fn test_json_config_suite_exits_with_success() {
    // Arrange.
    let dir = suite_dir();

    // Act.
    let output = Command::new(env!("CARGO_BIN_EXE_rspot"))
        .args(["test", "--no-color"])
        .arg(dir.join("rules.rspot"))
        .output()
        .unwrap();

    // Assert.
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn test_json_config_suite_passes_all_inline_tests() {
    // Arrange.
    let dir = suite_dir();

    // Act.
    let output = Command::new(env!("CARGO_BIN_EXE_rspot"))
        .args(["test", "--no-color"])
        .arg(dir.join("rules.rspot"))
        .output()
        .unwrap();

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(stdout.contains("Tests: 7 passed, 0 failed - Finished in "));
}

#[test]
fn analyze_json_config_suite_exits_with_failure_for_banned_keys() {
    // Arrange.
    let dir = suite_dir();

    // Act.
    let output = Command::new(env!("CARGO_BIN_EXE_rspot"))
        .args(["analyze", "--no-color"])
        .arg(dir.join("rules.rspot"))
        .arg(dir.join("repo"))
        .output()
        .unwrap();

    // Assert.
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn analyze_json_config_suite_reports_expected_summary_counts() {
    // Arrange.
    let dir = suite_dir();

    // Act.
    let output = Command::new(env!("CARGO_BIN_EXE_rspot"))
        .args(["analyze", "--no-color"])
        .arg(dir.join("rules.rspot"))
        .arg(dir.join("repo"))
        .output()
        .unwrap();

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(stdout.contains("Analyzed 8 file(s): 2 error(s), 2 warning(s), 0 info - Analysis took "));
}

#[test]
fn analyze_json_config_suite_reports_missing_companion_directories() {
    // Arrange.
    let dir = suite_dir();

    // Act.
    let output = Command::new(env!("CARGO_BIN_EXE_rspot"))
        .args(["analyze", "--no-color"])
        .arg(dir.join("rules.rspot"))
        .arg(dir.join("repo"))
        .output()
        .unwrap();

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();
    let billing_msg = "Directory 'services/billing' is missing 'appsettings.Development.json'.";
    let notif_msg = "Directory 'services/notifications' is missing 'appsettings.Development.json'.";
    let has_billing = stdout.contains("services/billing/appsettings.json (")
        && stdout
            .lines()
            .any(|line| line.contains("1:1") && line.contains(billing_msg));

    let has_notif = stdout.contains("services/notifications/appsettings.json (")
        && stdout
            .lines()
            .any(|line| line.contains("1:1") && line.contains(notif_msg));

    assert!(has_billing && has_notif);
}

#[test]
fn analyze_json_config_suite_reports_banned_nested_keys_only_under_security() {
    // Arrange.
    let dir = suite_dir();

    // Act.
    let output = Command::new(env!("CARGO_BIN_EXE_rspot"))
        .args(["analyze", "--no-color"])
        .arg(dir.join("rules.rspot"))
        .arg(dir.join("repo"))
        .output()
        .unwrap();

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();
    let banned_msg = "Banned key 'AllowPlainText' under 'Security'.";
    let has_billing = stdout.contains("services/billing/appsettings.json (")
        && stdout
            .lines()
            .any(|line| line.contains("7:3") && line.contains(banned_msg));

    let has_orders = stdout.contains("services/orders/appsettings.json (")
        && stdout
            .lines()
            .any(|line| line.contains("2:3") && line.contains(banned_msg));

    let has_catalog = stdout.contains("services/catalog/");

    assert!(has_billing && has_orders && !has_catalog);
}
