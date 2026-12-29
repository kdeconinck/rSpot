// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating derive transitive reachability and max depth limits. */

/** Returns a workspace detecting circular dependencies and indirect layer violations. */
export function circularDepsExampleWorkspace() {
  const definition = `// Feature: Transitive closure ('derive ... transitive') with 'max depth'
// Real case: Follow module dependency edges across arbitrarily many hops
// to catch circular dependencies (A -> B -> C -> A) and indirect layer
// violations (domain -> app -> infra).

source Deps from "**/deps/*.dep" {
  ignore comments "//"
  fact Edge
    match "edge" from:ident "->" to:ident "layer" layer:ident "target_layer" target_layer:ident
}

// Cycle-safe BFS per starting edge following 'to == from'.
// 'max depth 6' caps traversal at 6 hops; 'depth' stores the shortest count.
derive Graph.Reachable from Deps.Edge
  transitive on (to == from) as end
  max depth 6

// Every edge belonging to a cycle can reach its own 'from' module.
error CIRCULAR_DEPENDENCY
  for each r in Graph.Reachable
  where r.from == r.end.to
  message "Circular dependency from '{r.from}' back to itself ({r.depth} hop(s))."
  why "Break cycles by extracting a shared interface module."

// Detect indirect architectural leaks from 'domain' into 'infra'.
error LAYER_VIOLATION
  for each r in Graph.Reachable
  where r.layer == "domain" && r.end.target_layer == "infra"
  message "Domain module '{r.from}' reaches infra module '{r.end.to}' in {r.depth} hop(s)."
  why "Keep domain logic free of infrastructure dependencies."

test "flags direct self-cycle" {
  file "deps/self.dep" = """
    edge mod_a -> mod_a layer app target_layer app
  """;
  expect CIRCULAR_DEPENDENCY at 1
}

test "flags indirect domain to infra leak" {
  file "deps/layers.dep" = """
    edge order_domain -> order_port layer domain target_layer app
    edge order_port -> sql_repo layer app target_layer infra
  """;
  expect LAYER_VIOLATION at 1
}

test "allows clean layered graph" {
  file "deps/clean.dep" = """
    edge api -> order_domain layer web target_layer domain
    edge order_domain -> pricing layer domain target_layer domain
  """;
  expect none
}`;

  return {
    definition,
    files: [
      {
        path: "deps/modules.dep",
        text: `// Indirect 2-hop layer violation: auth_core (domain) -> redis_client (infra).
edge auth_core -> token_store layer domain target_layer app
edge token_store -> redis_client layer app target_layer infra

// 3-hop circular dependency: payments -> ledger -> audit -> payments.
// Try removing any one edge below to break the cycle!
edge payments -> ledger layer app target_layer app
edge ledger -> audit layer app target_layer app
edge audit -> payments layer app target_layer app
`,
      },
    ],
  };
}
