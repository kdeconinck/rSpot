// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating checked integer '+' and '-' arithmetic on line spans. */

/** Returns a workspace flagging function blocks that span more than a maximum number of lines. */
export function blockLengthExampleWorkspace() {
  const definition = `// Feature: Integer arithmetic ('+' and '-')
// Real case: Measure block length with 'r.end_line - r.line' and flag long functions.
// '+' adds ints (or concatenates strings); '-' subtracts ints. Both use checked i64 math.

source Code from "**/*.code" {
  // Extract each function block so 'line' and 'end_line' bound its body.
  fact Block match "fn" name:ident parens body:braces
}

// Compute the inclusive line count with '(r.end_line - r.line) + 1' or subtract directly.
warn LONG_BLOCK
  for each r in Code.Block
  where r.end_line - r.line > 5
  message "Function '{r.name}' spans too many lines (lines {r.line}-{r.end_line})."
  why "Split large functions into smaller helpers to keep reviews readable."

// Negative test: a 3-line block has end_line - line == 2 (<= 5).
test "allows short function" {
  file "short.code" = """
    fn ok() {
      step1()
    }
  """;
  expect none
}

// Positive test: a 7-line block has end_line - line == 6 (> 5).
test "flags long function" {
  file "long.code" = """
    fn big() {
      a()
      b()
      c()
      d()
      e()
    }
  """;
  expect LONG_BLOCK at 1
}`;

  return {
    definition,
    files: [
      {
        path: "src/service.code",
        text: `fn tiny() {
  return 1
}

fn process_order() {
  validate()
  reserve()
  charge()
  notify()
  record()
  finish()
}
`,
      },
    ],
  };
}
