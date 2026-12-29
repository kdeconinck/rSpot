// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating top-level require ... matching joins for unused imports. */

/** Returns a workspace detecting imported policy aliases that are never referenced in the file. */
export function unusedImportsExampleWorkspace() {
  const definition = `// Feature: Top-level 'require ... matching ... on (...)' join
// Real case: Every imported policy alias must be referenced at least once
// in the same file — otherwise it is dead code that should be removed.

source Policy from "**/*.policy" {
  // Skip // comments and "..." strings so mentions in prose do not count as usage.
  ignore comments "//"
  ignore strings "\\""

  // Fact 1: declared import alias (e.g. 'import "core/roles" as roles').
  fact Import match "import" path:str "as" alias:ident
  // Fact 2: qualified member access (e.g. 'roles.Admin') anywhere in code.
  fact Usage match alias:ident "." member:ident
}

// Top-level joins live OUTSIDE 'source' blocks so they run after every
// referenced source finishes extracting facts.
// Joining on '(file.path, alias)' ensures usage in file A never satisfies
// an unused import with the same alias in file B.
warn UNUSED_IMPORT
  require Policy.Import matching Policy.Usage on (file.path, alias)
  message "Import alias '{alias}' in '{file.path}' is never used."
  why "Remove unused imports to keep policy dependencies minimal."

// Positive test: 'roles' is matched by 'roles.Admin', while 'audit' (line 2) is unused.
test "flags unused import alias" {
  file "policies/billing.policy" = """
    import "core/roles" as roles
    import "core/audit" as audit
    rule allow_admin {
      permit roles.Admin
    }
  """;
  expect UNUSED_IMPORT at 2
}

// Edge case: comment and string mentions are ignored, so no Usage fact is created.
test "ignores mentions inside comments and strings" {
  file "policies/billing.policy" = """
    import "core/audit" as audit
    // audit.Record is commented out.
    rule note_only {
      note "audit.Record"
    }
  """;
  expect UNUSED_IMPORT at 1
}

// Negative test: a real 'roles.Admin' access satisfies the join.
test "accepts used import alias" {
  file "policies/billing.policy" = """
    import "core/roles" as roles
    rule allow_admin {
      permit roles.Admin
    }
  """;
  expect none
}`;

  return {
    definition,
    files: [
      {
        path: "policies/auth.policy",
        text: `import "core/roles" as roles
import "core/metrics" as metrics

rule check_access {
  // 'metrics.Count' in a comment does not count as real usage.
  permit roles.Admin
}
`,
      },
    ],
  };
}
