// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating group and cross-fact sum() aggregations on backend weights. */

/** Returns a workspace validating that traffic weights in every routing pool sum to 100. */
export function poolWeightsExampleWorkspace() {
  const definition = `// Feature: Numeric aggregation (sum)
// Real case: Verify backend traffic weights in each pool sum to 100, and compute
// peer weight totals across matching facts (excluding the current fact itself).

source Routing from "**/*.cfg" {
  ignore comments "#"
  // Cross-fact sum() totals the weights of OTHER backends in the same pool.
  fact Backend match "backend" pool:ident weight:int {
    peer_weight = sum(matching Routing.Backend on (pool), weight)
  }
}

// Group sum() totals an integer field (including int captures) across the group.
error POOL_WEIGHT_MISMATCH
  group Routing.Backend by (file.path, pool)
  where sum(weight) != 100
  message "Pool '{pool}' weights sum to {sum(weight)}, expected 100."
  why "Every routing pool must allocate exactly 100% of traffic."

// Negative test: weights 60 + 40 == 100 pass cleanly.
test "accepts balanced pool weights" {
  file "routes.cfg" = """
    backend api 60
    backend api 40
  """;
  expect none
}

// Positive test: weights 70 + 20 == 90 fail on line 1.
test "flags unbalanced pool weights" {
  file "routes.cfg" = """
    backend web 70
    backend web 20
  """;
  expect POOL_WEIGHT_MISMATCH at 1
}`;

  return {
    definition,
    files: [
      {
        path: "config/routes.cfg",
        text: `# Routing pool weights
backend api 60
backend api 40
backend web 70
backend web 20
`,
      },
    ],
  };
}
