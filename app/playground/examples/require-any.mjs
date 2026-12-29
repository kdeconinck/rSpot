// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating repository-level require any rules with unlocated diagnostics. */

/** Returns a workspace requiring at least one LICENSE file across the repository. */
export function requireAnyExampleWorkspace() {
  const definition = `// Feature: Repository-level presence (require any <Source>.<Fact>)
// Real case: Report once under 'Repository' when a fact has zero instances anywhere.
// Pairs with 'fact ... per file' so even an empty LICENSE file satisfies the rule.

source License from "**/LICENSE" {
  fact File per file
}

// Emits a single unlocated finding when no License.File fact exists.
// 'message' and 'why' cannot reference fact fields.
error MISSING_LICENSE
  require any License.File
  message "The repository has no LICENSE file."
  why "Every repository must declare a license."
  tags "compliance"

// Positive test: omit 'at <line>' when asserting an unlocated finding.
test "reports missing LICENSE" {
  file "README.md" = """
    # Demo
  """;
  expect MISSING_LICENSE
}

// Negative test: an empty LICENSE file satisfies 'require any'.
test "accepts empty LICENSE file" {
  file "LICENSE" = """""";
  expect none
}`;

  return {
    definition,
    files: [
      { path: "README.md", text: "# Demo repository\n" },
      { path: "src/main.rs", text: "fn main() {}\n" },
    ],
  };
}
