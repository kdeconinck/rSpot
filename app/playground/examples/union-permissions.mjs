// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating derive ... union across C#, Rego, and Terraform sources. */

/** Returns a workspace combining Permission facts from three sources without deduplication. */
export function unionPermissionsExampleWorkspace() {
  const definition = `// Feature: Combining facts from multiple sources (derive ... union)
// Real case: Merge Permission facts from C#, Rego, and Terraform into one set
// so a single group rule can track every permission declared across stacks.

source CSharp from "**/*.cs" {
  ignore comments "//"
  fact Permission match "RequirePermission" "(" name:str ")"
}

source Rego from "**/*.rego" {
  ignore comments "#"
  fact Permission match "allow" name:str
}

source Terraform from "**/*.tf" {
  ignore comments "#"
  fact Permission match "permission" "=" name:str
}

derive All.Permission from CSharp.Permission
  union Rego.Permission
  union Terraform.Permission

// No deduplication: identical names from different sources remain separate facts.
warn DUPLICATE_PERMISSION
  group All.Permission by (name)
  where count() > 1
  message "Permission {name} is declared {count()} times across sources."
  why "Review permissions defined in more than one policy layer."

// Negative test: distinct names across sources produce no finding.
test "accepts distinct permissions across sources" {
  file "a.cs" = """
    RequirePermission("users.read")
  """;
  file "b.rego" = """
    allow "users.write"
  """;
  file "c.tf" = """
    permission = "billing.view"
  """;
  expect none
}

// Positive test: matching names from two sources trigger once at the first file/line.
test "flags permissions declared across multiple sources" {
  file "a.cs" = """
    RequirePermission("users.write")
  """;
  file "b.rego" = """
    allow "users.write"
  """;
  expect DUPLICATE_PERMISSION at 1
}`;

  return {
    definition,
    files: [
      {
        path: "api/UsersController.cs",
        text: `// Application permission checks
RequirePermission("users.write")
RequirePermission("users.read")
`,
      },
      {
        path: "policy/authz.rego",
        text: `# Policy permission grants
allow "users.write"
allow "audit.read"
`,
      },
      {
        path: "infra/iam.tf",
        text: `# Infrastructure IAM permissions
permission = "users.write"
permission = "logs.export"
`,
      },
    ],
  };
}
