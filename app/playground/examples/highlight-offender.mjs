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
  preset csharp

  // Matches the full 'app.Get' sequence, but underlines only 'Get'.
  warn USE_MAP_GET
    forbid "app" "." verb:ident
    where verb == "Get"
    report verb
    message "Use 'app.MapGet' instead of 'app.{verb}'."
    why "Standardize minimal API route registration calls."

  // Matches 'DateTime.Now', underlines only 'Now'.
  warn USE_UTC_NOW
    forbid "DateTime" "." member:"Now"
    report member
    message "Use 'DateTime.UtcNow' instead of 'DateTime.{member}'."
    why "Local wall-clock time breaks across regions and DST shifts."
}

test "reports only the offending verb capture" on CSharp """
  app.Get("/health", Check);
""" expect USE_MAP_GET at 1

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
