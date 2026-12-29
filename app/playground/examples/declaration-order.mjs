// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating positional before and after ordering relations. */

/** Returns a workspace enforcing that package declarations precede rules and rules follow packages. */
export function declarationOrderExampleWorkspace() {
  const definition = `// Feature: Positional 'before' and 'after' relations
// Real case: Enforce clean file layout in policy modules — a 'package'
// header must come before any rule, and every rule must appear after it.

source Policy from "**/*.policy" {
  // Skip // comments so commented-out headers or rules are ignored.
  ignore comments "//"

  // Extract both declaration kinds so top-level positional rules can compare
  // their token offsets within the same file.
  fact Package match "package" name:ident
  fact Rule match "rule" name:ident braces
}

// 'require A before B' flags any A with NO B appearing later in the same file.
// Use this to catch empty policy files that declare a package but zero rules.
warn PACKAGE_NEEDS_RULE
  require Policy.Package before Policy.Rule
  message "Package '{name}' has no rule following it."
  why "Remove empty policy files or declare at least one rule."

// 'require A after B' flags any A with NO B appearing earlier in the same file.
// Use this to catch rules declared before (or without) a 'package' header.
error RULE_AFTER_PACKAGE
  require Policy.Rule after Policy.Package
  message "Rule '{name}' must appear after a 'package' declaration."
  why "Every rule belongs to an explicitly declared package at the top."

// Negative test: 'package auth' precedes 'rule allow_user', satisfying both rules.
test "accepts package followed by rule" {
  file "policies/ok.policy" = """
    package auth
    rule allow_user {}
  """;
  expect none
}

// Positive test: no Package precedes 'rule allow_user' -> RULE_AFTER_PACKAGE.
test "flags rule with no preceding package" {
  file "policies/bad.policy" = """
    rule allow_user {}
  """;
  expect RULE_AFTER_PACKAGE at 1
}

// Positive test: no Rule follows 'package auth' -> PACKAGE_NEEDS_RULE.
test "flags package with no following rule" {
  file "policies/empty.policy" = """
    package auth
  """;
  expect PACKAGE_NEEDS_RULE at 1
}`;

  return {
    definition,
    files: [
      {
        path: "policies/good.policy",
        text: `package auth

rule allow_member {
  permit true
}
`,
      },
      {
        path: "policies/misordered.policy",
        text: `// Rule appears BEFORE the package header -> both rules trigger!
rule orphan_rule {
  permit true
}

package billing
`,
      },
    ],
  };
}
