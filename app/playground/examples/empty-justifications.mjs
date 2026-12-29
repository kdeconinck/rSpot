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
  preset csharp

  // Nested 'match' searches ONLY inside the balanced 'parens' group
  // and points the diagnostic span directly at the inner match.
  info EMPTY_JUSTIFICATION
    forbid "SuppressMessage" parens match ("Justification" "=" reason:str)
    where reason.unquote().trim() == ""
    message "SuppressMessage has an empty justification ({reason})."
    why "Explain why a static-analysis rule is suppressed."
}

source Config from "**/*.json" {
  preset json

  // A 'fact' with nested 'match' emits ONE fact per inner entry found
  // inside the outer balanced 'braces' group.
  fact FeatureFlag
    match "\\"feature_flags\\"" ":" braces match (key:str ":" state:ident) {
      name = key.unquote()
    }

  warn FLAG_DISABLED_IN_PROD
    for each f in FeatureFlag
    where f.state == "false"
    message "Feature flag '{f.name}' is disabled in production config."
    why "Remove stale disabled flags after rollout completes."
}

test "flags blank Justification inside SuppressMessage" on CSharp """
  [SuppressMessage("Design", "CA1031", Justification = "   ")]
""" expect EMPTY_JUSTIFICATION at 1

test "allows meaningful Justification" on CSharp """
  [SuppressMessage("Style", "IDE0060", Justification = "Matches delegate.")]
""" expect none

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
