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

// Parse directed dependency edges annotated with source and target layers.
source Deps from "**/deps/*.dep" {
  ignore comments "//"
  fact Edge
    match "edge" from:ident "->" to:ident "layer" layer:ident "target_layer" target_layer:ident
}

// Cycle-safe BFS starting from each Edge, stepping whenever one edge's 'to'
// equals the next edge's 'from':
// - 'as end' binds the final reachable edge in the path as 'end.<field>'.
// - 'max depth 6' stops exploration after 6 hops so large graphs stay fast.
// - 'r.depth' is added automatically with the shortest hop count (1, 2, ...).
derive Graph.Reachable from Deps.Edge
  transitive on (to == from) as end
  max depth 6

// Every edge participating in a cycle can follow edges back to its own 'from' module.
// (Direct self-cycle A -> A has depth 1; 3-node cycle A -> B -> C -> A has depth 3.)
error CIRCULAR_DEPENDENCY
  for each r in Graph.Reachable
  where r.from == r.end.to
  message "Circular dependency from '{r.from}' back to itself ({r.depth} hop(s))."
  why "Break cycles by extracting a shared interface module."

// Catches indirect architectural leaks: a 'domain' edge that eventually reaches
// any 'infra' target even through intermediate 'app' modules.
error LAYER_VIOLATION
  for each r in Graph.Reachable
  where r.layer == "domain" && r.end.target_layer == "infra"
  message "Domain module '{r.from}' reaches infra module '{r.end.to}' in {r.depth} hop(s)."
  why "Keep domain logic free of infrastructure dependencies."

// Positive test: 1-hop self-loop mod_a -> mod_a satisfies r.from == r.end.to.
test "flags direct self-cycle" {
  file "deps/self.dep" = """
    edge mod_a -> mod_a layer app target_layer app
  """;
  expect CIRCULAR_DEPENDENCY at 1
}

// Positive test: 2-hop leak domain -> app -> infra satisfies LAYER_VIOLATION.
test "flags indirect domain to infra leak" {
  file "deps/layers.dep" = """
    edge order_domain -> order_port layer domain target_layer app
    edge order_port -> sql_repo layer app target_layer infra
  """;
  expect LAYER_VIOLATION at 1
}

// Negative test: web -> domain -> domain has no cycles and never reaches infra.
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
