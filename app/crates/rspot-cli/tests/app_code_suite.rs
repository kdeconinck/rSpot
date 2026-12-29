// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! End-to-end validation tests for the Phase 55 application code suite example.
use std::path::PathBuf;
use std::process::Command;

fn suite_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("..")
        .join("examples")
        .join("app-code-suite")
}

#[test]
fn test_app_code_suite_exits_with_success() {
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
fn test_app_code_suite_passes_all_inline_tests() {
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

    assert!(stdout.contains("Tests: 14 passed, 0 failed - Finished in "));
}

#[test]
fn analyze_app_code_suite_exits_with_failure_for_duplicate_route() {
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
fn analyze_app_code_suite_reports_expected_summary_counts() {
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

    assert!(stdout.contains("Analyzed 5 file(s): 1 error(s), 6 warning(s), 1 info - Analysis took "));
}

#[test]
fn analyze_app_code_suite_reports_style_violations_and_exclusions() {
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
    let has_console = stdout.contains("src/Orders/OrdersEndpoints.cs (")
        && stdout
            .lines()
            .any(|line| line.contains("8:9") && line.contains("Avoid 'Console.WriteLine' in application code."));

    let has_billing_now = stdout.contains("src/Billing/BillingEndpoints.cs (")
        && stdout
            .lines()
            .any(|line| line.contains("12:21") && line.contains("Use 'DateTime.UtcNow' instead of 'DateTime.Now'."));

    let has_interp_now = stdout.contains("src/Health/HealthEndpoints.cs (")
        && stdout
            .lines()
            .any(|line| line.contains("8:31") && line.contains("Use 'DateTime.UtcNow' instead of 'DateTime.Now'."));

    let has_excluded = stdout.contains("src/Tests/") || stdout.contains("src/Generated/");

    assert!(has_console && has_billing_now && has_interp_now && !has_excluded);
}

#[test]
fn analyze_app_code_suite_reports_missing_and_empty_attribute_reasons() {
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
    let has_missing = stdout.contains("src/Billing/BillingEndpoints.cs (")
        && stdout.lines().any(|line| {
            line.contains("8:6") && line.contains("SuppressMessage is missing a 'Justification' argument.")
        });
    let has_empty = stdout.contains("src/Billing/BillingEndpoints.cs (")
        && stdout.lines().any(|line| {
            line.contains("9:42") && line.contains("SuppressMessage has an empty justification (\"   \").")
        });

    assert!(has_missing && has_empty);
}

#[test]
fn analyze_app_code_suite_reports_missing_chained_calls_and_duplicate_route() {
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
    let has_missing_auth = stdout.contains("src/Orders/OrdersEndpoints.cs (")
        && stdout
            .lines()
            .any(|line| line.contains("10:13") && line.contains("Route 'MapGet /orders' must declare auth policy."));

    let has_missing_tags = stdout.contains("src/Orders/OrdersEndpoints.cs (")
        && stdout.lines().any(|line| {
            line.contains("13:13") && line.contains("Route 'MapPost /orders' is missing '.WithTags(...)'.")
        });
    let has_dup_route = stdout.contains("src/Users/UsersEndpoints.cs (")
        && stdout
            .lines()
            .any(|line| line.contains("15:13") && line.contains("Route 'MapGet /users' is registered more than once."));

    assert!(has_missing_auth && has_missing_tags && has_dup_route);
}
