// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating per-file facts for empty files and companion-file checks. */

/** Returns a workspace requiring a README.md (even if empty) in every source directory. */
export function perFileFactsExampleWorkspace() {
  const definition = `// Feature: Per-file facts (fact <Name> per file)
// Real case: Emit exactly one fact per matching file — including empty files and
// comment-only files — at line 1 with an empty span (0..0) for existence checks.

source Code from "**/*.rs" {
  // Produces one File record per .rs file even when the file has no tokens.
  fact File per file {
    is_root = file.dir == ""
  }
}

source Readme from "**/README.md" {
  // An empty README.md still emits a fact so 'require ... on (file.dir)' succeeds.
  fact File per file
}

// Require a README.md in every directory that contains at least one .rs file.
error MISSING_README
  require Code.File matching Readme.File on (file.dir)
  message "Directory '{file.dir}' is missing README.md."
  why "Every source directory needs a README.md, even if initially empty."

// Negative test: an empty README.md still satisfies the join.
test "accepts empty companion README" {
  file "ok/lib.rs" = """
    // empty module
  """;
  file "ok/README.md" = """""";
  expect none
}

// Positive test: directory with only an empty .rs file and no README is flagged.
test "flags directory missing README" {
  file "missing/lib.rs" = """""";
  expect MISSING_README at 1
}`;

  return {
    definition,
    files: [
      { path: "auth/lib.rs", text: "// Auth module\n" },
      { path: "auth/README.md", text: "" },
      { path: "billing/lib.rs", text: "" },
      { path: "billing/invoice.rs", text: "// Invoice helpers\n" },
    ],
  };
}
