// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating integer start/end metadata for same-line ordering. */

/** Returns a workspace enforcing auth() before handle() on the same line using numeric start/end offsets. */
export function sameLineOrderExampleWorkspace() {
  const definition = `// Feature: Integer byte-offset metadata (start, end)
// Real case: Verify auth() appears before handle() on the same line.
// Text 'span' sorts "7..14" after "15..24"; integer 'start' and 'end' compare numerically.

source Pipeline from "**/*.pipe" {
  ignore comments "#"
  fact Auth match "auth" "(" name:ident ")"
  fact Handle match "handle" "(" name:ident ")"
}

// Compare integer 'start' offsets (not text 'span') so single-digit offsets never mis-sort.
derive Order.OutOfOrder from Pipeline.Handle
  join Pipeline.Auth as a on (file.path, line)
  where a.start > start

error AUTH_AFTER_HANDLE
  for each h in Order.OutOfOrder
  message "auth({h.a.name}) at {h.a.start}..{h.a.end} must precede handle({h.name}) at {h.start}..{h.end}."
  why "Use integer 'start'/'end' byte offsets when ordering facts on the same line."

// Negative test: auth(x) at 7..14 precedes handle(x) at 15..24 ("7..14" > "15..24" as text, but 7 < 15).
test "accepts auth before handle even across digit widths" {
  file "ok.pipe" = """
    pipe : auth(x) handle(x)
  """;
  expect none
}

// Positive test: handle(x) at 7..16 precedes auth(x) at 17..24 (17 > 7).
test "flags auth after handle on the same line" {
  file "bad.pipe" = """
    pipe : handle(x) auth(x)
  """;
  expect AUTH_AFTER_HANDLE at 1
}`;

  return {
    definition,
    files: [
      {
        path: "routes/orders.pipe",
        text: `# Pipeline declarations
pipe : auth(get) handle(get)
pipe : handle(delete) auth(delete)
`,
      },
    ],
  };
}
