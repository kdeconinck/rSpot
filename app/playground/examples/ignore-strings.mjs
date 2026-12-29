// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating ignore comments, ignore strings, and interpolation holes. */

/** Returns a workspace showing how to skip comments/strings while checking interpolation holes. */
export function ignoreStringsExampleWorkspace() {
  const definition = `// Feature: ignore comments, ignore strings, and except interpolation holes
// Real case: Ban DateTime.Now in C# without triggering false positives
// in comments, error messages, or SQL templates — while still catching
// real calls hidden inside $"...{DateTime.Now}" string interpolations.

source CSharp from "**/*.cs" {
  // Single markers ("//") skip to end of line.
  // Paired markers ("/*".."*/") skip until the closing delimiter.
  ignore comments "//", "/*".."*/"

  // Plain "..." strings use backslash escapes.
  // Verbatim @"...".."" strings use doubled quotes ("").
  // 'except "$\\"".."{", "$@\\"".."{"' pauses skipping inside {...} holes
  // so code executed inside interpolated strings is STILL tokenized and checked.
  ignore strings "\\"", "@\\"".."\\"" except "$\\"".."{", "$@\\"".."{"

  // Matches the three-token sequence DateTime, '.', Now anywhere scanning is active.
  warn NO_LOCAL_CLOCK
    forbid "DateTime" "." "Now"
    message "Replace 'DateTime.Now' with 'DateTime.UtcNow'."
    why "UTC timestamps stay consistent across regions and DST changes."
}

// Negative test: both line and block comments are skipped before matching.
test "ignores matches in line and block comments" on CSharp """
  // DateTime.Now
  /* DateTime.Now */
""" expect none

// Negative test: both regular "..." and verbatim @"..." strings are skipped.
test "ignores matches in plain and verbatim strings" on CSharp """
  var msg = "Use DateTime.Now carefully";
  var doc = @"Example: DateTime.Now";
""" expect none

// Positive test: the 'except' clause re-enables scanning inside {...} holes.
test "catches DateTime.Now inside an interpolation hole" on CSharp """
  var key = $"export-{DateTime.Now}";
""" expect NO_LOCAL_CLOCK at 1`;

  return {
    definition,
    files: [
      {
        path: "src/ReportName.cs",
        text: `// This comment mentions DateTime.Now and is ignored.
public class ReportName {
  /* Block comment mentioning DateTime.Now is also ignored. */
  public const string Help = "Never call DateTime.Now directly.";
  public const string Sql = @"SELECT 'DateTime.Now' AS note;";

  // Code inside an interpolated string hole IS scanned and flagged:
  public string Build() => $"report-{DateTime.Now}";
}
`,
      },
    ],
  };
}
