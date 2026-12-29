// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating top-level group ... by (...) with count() and count(Source.Fact). */

/** Returns a workspace enforcing minimum and maximum allow rule counts per package directory. */
export function packageQuotasExampleWorkspace() {
  const definition = `// Feature: Top-level aggregation ('group ... by (...)' with 'count()')
// Real case: Every policy package directory must define at least one
// 'allow' rule, and no directory may accumulate more than 2 allow rules.

source Policy from "**/*.policy" {
  // Skip // comments so commented-out headers or rules are not counted.
  ignore comments "//"
  // Package facts give each directory a bucket even when it has zero allow rules.
  fact Package match "package" name:ident
  // Allow facts are counted per directory in both aggregation rules below.
  fact Allow match "allow" name:ident braces
}

// Cross-fact count: groups Policy.Package facts by 'file.dir', then
// 'count(Policy.Allow)' counts Allow facts sharing that exact same directory key.
// Anchors on the first Package fact in each violating directory.
warn PACKAGE_NO_ALLOW
  group Policy.Package by (file.dir)
  where count(Policy.Allow) == 0
  message "Package '{file.dir}' has {count(Policy.Allow)} allow rules."
  why "Every package must explicitly declare at least one allow decision."

// Self count: groups Policy.Allow facts by 'file.dir', then 'count()' counts
// how many Allow facts are in that group.
// Emits ONE diagnostic per violating directory, anchored on its first Allow fact.
warn TOO_MANY_ALLOWS
  group Policy.Allow by (file.dir)
  where count() > 2
  message "Directory '{file.dir}' defines {count} allow rules (max 2)."
  why "Split overly broad packages into smaller directories."

// Positive test: package has 0 allow rules -> anchored on 'package reporting' (line 1).
test "flags package directory with zero allow rules" {
  file "policies/reporting/exports.policy" = """
    package reporting
  """;
  expect PACKAGE_NO_ALLOW at 1
}

// Positive test: 3 allow rules exceed max 2 -> anchored on first 'allow a' (line 2).
test "flags directory exceeding two allow rules" {
  file "policies/billing/a.policy" = """
    package billing
    allow a {}
    allow b {}
    allow c {}
  """;
  expect TOO_MANY_ALLOWS at 2
}`;

  return {
    definition,
    files: [
      {
        path: "policies/auth/access.policy",
        text: `// Healthy package: 1 allow rule (between 1 and 2).
package auth
allow member_read {}
`,
      },
      {
        path: "policies/reporting/exports.policy",
        text: `// Zero allow rules -> triggers PACKAGE_NO_ALLOW.
package reporting
`,
      },
      {
        path: "policies/billing/invoices.policy",
        text: `// Three allow rules -> triggers TOO_MANY_ALLOWS once for the group.
package billing
allow view_invoice {}
allow pay_invoice {}
allow refund_invoice {}
`,
      },
    ],
  };
}
