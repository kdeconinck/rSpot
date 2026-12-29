// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating nested match inside balanced parens and braces. */

/** Returns a workspace inspecting attribute justifications and JSON override keys safely. */
export function emptyJustificationsExampleWorkspace() {
  const definition = `// Feature: Nested 'match' on balanced delimiters (parens / braces)
// Real case: Inspect inside a specific C# attribute or JSON block without
// accidentally matching across closing delimiters into neighboring lines.

source CSharp from "**/*.cs" {
  // Skip C# comments and plain/verbatim string literals.
  preset csharp

  // Nested 'match' searches ONLY inside the balanced 'parens' group
  // and points the diagnostic span directly at 'Justification = "..."'.
  // '.unquote().trim() == ""' catches both "" and whitespace-only values.
  info EMPTY_JUSTIFICATION
    forbid "SuppressMessage" parens match ("Justification" "=" reason:str)
    where reason.unquote().trim() == ""
    message "SuppressMessage has an empty justification ({reason})."
    why "Explain why a static-analysis rule is suppressed."
}

source Config from "**/*.json" {
  // 'preset json' keeps JSON key/value strings visible as tokens.
  preset json

  // A 'fact' with nested 'match' emits ONE fact per inner key:value pair
  // inside the outer "feature_flags" balanced 'braces' object.
  // Escaped \\" matches the surrounding quotes of a JSON key token.
  fact FeatureFlag
    match "\\"feature_flags\\"" ":" braces match (key:str ":" state:ident) {
      // Strip quotes once so rules and messages can use 'f.name' directly.
      name = key.unquote()
    }

  // Evaluates each extracted FeatureFlag fact and flags entries set to false.
  warn FLAG_DISABLED_IN_PROD
    for each f in FeatureFlag
    where f.state == "false"
    message "Feature flag '{f.name}' is disabled in production config."
    why "Remove stale disabled flags after rollout completes."
}

// Positive test: whitespace-only Justification triggers EMPTY_JUSTIFICATION.
test "flags blank Justification inside SuppressMessage" on CSharp """
  [SuppressMessage("Design", "CA1031", Justification = "   ")]
""" expect EMPTY_JUSTIFICATION at 1

// Negative test: non-empty Justification passes the 'where' guard.
test "allows meaningful Justification" on CSharp """
  [SuppressMessage("Style", "IDE0060", Justification = "Matches delegate.")]
""" expect none

// Positive test: inner 'match' emits a FeatureFlag fact with state == "false".
test "flags disabled flag inside feature_flags object" on Config """
  { "feature_flags": { "new_checkout": false } }
""" expect FLAG_DISABLED_IN_PROD at 1`;

  return {
    definition,
    files: [
      {
        path: "src/LegacyAdapter.cs",
        text: `// Two adjacent attributes: nested 'match' stays strictly inside each (...).
[SuppressMessage("Style", "IDE0060", Justification = "Required by interface.")]
[SuppressMessage("Design", "CA1031", Justification = "   ")]
public class LegacyAdapter {}
`,
      },
      {
        path: "config/prod.json",
        text: `{
  "feature_flags": {
    "dark_mode": true,
    "legacy_checkout": false
  }
}
`,
      },
    ],
  };
}
