// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! End-to-end validation tests for the Phase 54 declarative policy suite example.
use std::path::PathBuf;
use std::process::Command;

fn suite_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("..")
        .join("examples")
        .join("policy-suite")
}

#[test]
fn test_policy_suite_exits_with_success() {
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
fn test_policy_suite_passes_all_inline_tests() {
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

    assert!(stdout.contains("Tests: 9 passed, 0 failed - Finished in "));
}

#[test]
fn analyze_policy_suite_exits_with_failure_for_duplicate_rule() {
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
fn analyze_policy_suite_reports_expected_summary_counts() {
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

    assert!(stdout.contains("Analyzed 6 file(s): 1 error(s), 4 warning(s), 0 info - Analysis took "));
}

#[test]
fn analyze_policy_suite_reports_package_scoped_duplicate_rule() {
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
    let dup_msg = "Duplicate rule 'allow_admin' in package 'policies/billing'.";
    let has_dup = stdout.contains("policies/billing/refunds_policy.policy (")
        && stdout
            .lines()
            .any(|line| line.contains("7:1") && line.contains(dup_msg));

    let has_auth = stdout.contains("policies/auth/");

    assert!(has_dup && !has_auth);
}

#[test]
fn analyze_policy_suite_reports_unused_imports_ignoring_strings_and_comments() {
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
    let metrics_msg = "Import alias 'metrics' in 'policies/billing/invoices_policy.policy' is never used.";
    let audit_msg = "Import alias 'audit' in 'policies/billing/refunds_policy.policy' is never used.";
    let has_metrics = stdout.contains("policies/billing/invoices_policy.policy (")
        && stdout
            .lines()
            .any(|line| line.contains("5:1") && line.contains(metrics_msg));

    let has_audit = stdout.contains("policies/billing/refunds_policy.policy (")
        && stdout
            .lines()
            .any(|line| line.contains("5:1") && line.contains(audit_msg));

    let has_audit_dir = stdout.contains("policies/audit/");

    assert!(has_metrics && has_audit && !has_audit_dir);
}

#[test]
fn analyze_policy_suite_reports_invalid_policy_filenames() {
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
    let credits_msg = "Policy file 'Credits.policy' must be lowercase and end with '_policy.policy'.";
    let exports_msg = "Policy file 'exports.policy' must be lowercase and end with '_policy.policy'.";
    let has_credits = stdout.contains("policies/billing/Credits.policy (")
        && stdout
            .lines()
            .any(|line| line.contains("2:1") && line.contains(credits_msg));

    let has_exports = stdout.contains("policies/reporting/exports.policy (")
        && stdout
            .lines()
            .any(|line| line.contains("2:1") && line.contains(exports_msg));

    assert!(has_credits && has_exports);
}
