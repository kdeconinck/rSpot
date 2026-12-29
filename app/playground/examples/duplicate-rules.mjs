// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating cross-file uniqueness scoped by directory with unique ... by. */

/** Returns a workspace detecting duplicate policy rule names within the same package directory. */
export function duplicateRulesExampleWorkspace() {
  const definition = `// Feature: Cross-file duplicate detection ('unique ... by (...)')
// Real case: Policy rule names may repeat across DIFFERENT packages
// (auth vs billing), but two files inside the SAME package directory
// must never define the same rule name.

source Policy from "**/*.policy" {
  // Skip // comments so commented-out rule headers do not create Rule facts.
  ignore comments "//"

  // Extract each rule's name and balanced {...} body across all .policy files.
  fact Rule match "rule" name:ident braces

  // Composite key '(file.dir, name)' scopes uniqueness per package directory:
  // - All facts across matched files are sorted deterministically by path and offset.
  // - The first occurrence of each (dir, name) pair is kept; duplicates are flagged.
  error DUPLICATE_RULE
    unique Rule by (file.dir, name)
    message "Duplicate rule '{name}' in package '{file.dir}'."
    why "Rule names must be unique within each package directory."
}

// Negative test: same rule name in different directories ('auth' vs 'billing').
test "allows identical rule names in different packages" {
  file "policies/auth/access.policy" = """
    rule allow_admin {}
  """;
  file "policies/billing/invoices.policy" = """
    rule allow_admin {}
  """;
  expect none
}

// Positive test: two files share the same 'file.dir' ('policies/billing') and name.
test "flags duplicate rule names across files in the same package" {
  file "policies/billing/invoices.policy" = """
    rule allow_admin {}
  """;
  file "policies/billing/refunds.policy" = """
    rule allow_admin {}
  """;
  expect DUPLICATE_RULE at 1
}`;

  return {
    definition,
    files: [
      {
        path: "policies/auth/access.policy",
        text: `// Same rule name in a different package directory is allowed.
rule allow_admin {
  permit true
}
`,
      },
      {
        path: "policies/billing/invoices.policy",
        text: `rule allow_admin {
  permit true
}
`,
      },
      {
        path: "policies/billing/refunds.policy",
        text: `// Duplicate inside policies/billing -> flagged!
rule allow_admin {
  permit true
}
`,
      },
    ],
  };
}
