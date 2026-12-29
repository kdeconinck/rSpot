// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating targeted diagnostic spans using the report keyword. */

/** Returns a workspace underlining only the offending capture inside a larger context pattern. */
export function highlightOffenderExampleWorkspace() {
  const definition = `// Feature: Targeted diagnostic spans ('report <capture>')
// Real case: When flagging 'app.Get(...)' or 'DateTime.Now', surrounding
// tokens must still match for context — but underlining ONLY the offending
// member keeps diagnostics sharp and quick to scan in editors and CI.

source CSharp from "**/*.cs" {
  // Skip C# comments and non-interpolated string literals.
  preset csharp

  // Matches the full sequence 'app . <verb>' for context, filters to 'Get',
  // and uses 'report verb' so the diagnostic underlines ONLY 'Get' instead of 'app.Get'.
  warn USE_MAP_GET
    forbid "app" "." verb:ident
    where verb == "Get"
    report verb
    message "Use 'app.MapGet' instead of 'app.{verb}'."
    why "Standardize minimal API route registration calls."

  // Matches 'DateTime . Now' for context, but 'report member' points the span
  // directly at 'Now' — the exact token the developer needs to replace with 'UtcNow'.
  warn USE_UTC_NOW
    forbid "DateTime" "." member:"Now"
    report member
    message "Use 'DateTime.UtcNow' instead of 'DateTime.{member}'."
    why "Local wall-clock time breaks across regions and DST shifts."
}

// Positive test: matches 'app.Get' and reports only the 'verb' capture span.
test "reports only the offending verb capture" on CSharp """
  app.Get("/health", Check);
""" expect USE_MAP_GET at 1

// Negative test: 'MapGet' does not satisfy 'where verb == "Get"'.
test "accepts MapGet" on CSharp """
  app.MapGet("/health", Check);
""" expect none`;

  return {
    definition,
    files: [
      {
        path: "src/Program.cs",
        text: `// Click each finding on the right to see ONLY the offending token selected!
app.Get("/health", CheckHealth);
app.MapGet("/ready", CheckReady);

var timestamp = DateTime.Now;
`,
      },
    ],
  };
}
