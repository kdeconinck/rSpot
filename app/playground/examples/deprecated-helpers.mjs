// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating top-level forbid ... matching joins across separate sources. */

/** Returns a workspace blocking calls to helper functions listed in a central deprecations file. */
export function deprecatedHelpersExampleWorkspace() {
  const definition = `// Feature: Top-level 'forbid ... matching ... on (...)' join
// Real case: Maintain a central 'deprecated.list' of retired helper names
// and automatically flag any policy file that still calls one of them.

// Source 1: central denylist declaring each retired helper name.
source Deprecations from "**/deprecated.list" {
  ignore comments "//"
  fact Retired match "deprecate" name:ident
}

// Source 2: policy files calling helpers via 'shared.<name>'.
source Policy from "**/*.policy" {
  ignore comments "//"
  fact Call match "shared" "." name:ident
}

// Opposite of 'require matching': runs at top level after both sources finish,
// and flags every left fact (Policy.Call) that DOES match a right fact
// (Deprecations.Retired) on the shared join key '(name)'.
error DEPRECATED_HELPER
  forbid Policy.Call matching Deprecations.Retired on (name)
  message "Helper 'shared.{name}' is deprecated — replace it."
  why "Retired helpers are scheduled for removal in the next release."

// Positive test: 'legacy_auth' appears in both sources -> error on line 2 of auth.policy.
test "flags call listed in deprecated.list" {
  file "deprecated.list" = """
    deprecate legacy_auth
  """;
  file "policies/auth.policy" = """
    rule check {
      shared.legacy_auth
    }
  """;
  expect DEPRECATED_HELPER at 2
}

// Negative test: 'current_auth' has no matching Retired fact in deprecated.list.
test "allows active helper not in deprecated.list" {
  file "deprecated.list" = """
    deprecate legacy_auth
  """;
  file "policies/auth.policy" = """
    rule check {
      shared.current_auth
    }
  """;
  expect none
}`;

  return {
    definition,
    files: [
      {
        path: "deprecated.list",
        text: `// Central list of retired shared helpers
deprecate legacy_auth
deprecate v1_rate_limit
`,
      },
      {
        path: "policies/billing.policy",
        text: `rule charge_card {
  shared.current_auth
  shared.legacy_auth
}
`,
      },
    ],
  };
}
