// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Real-world architecture suite showcasing derive, join, left join, transitive, and max depth. */

const architectureRules = `// Real-world service architecture & dependency-graph guardrails.
// Showcases: derive ... join, derive ... left join with <alias>.matched,
// multi-hop chaining across 4 sources, top-level 'for each',
// and cycle-safe 'transitive' reachability with 'max depth'.

// Routes point to handler names.
source Routes from "**/routes/*.api" {
  ignore comments "//"
  fact Route match verb:("GET" | "POST" | "DELETE") path:str "->" handler:ident
}

// Handlers belong to a service.
source Handlers from "**/handlers/*.handler" {
  ignore comments "//"
  fact Handler match "handler" name:ident "service" service:ident
}

// Services declare their owning team and lifecycle tier.
source Services from "**/services/*.svc" {
  ignore comments "//"
  fact Service match "service" name:ident "owner" owner:ident "tier" tier:ident
}

// Module dependency graph edges (used for cycles and layer boundaries).
source Deps from "**/deps/*.dep" {
  ignore comments "//"
  fact Edge match "edge" from:ident "->" to:ident "layer" layer:ident "target_layer" target_layer:ident
}

// Step 1: Inner join Routes -> Handlers (chaining fact sets across sources).
derive Flow.RouteHandler from Routes.Route
  join Handlers.Handler as h on (handler == name) {
    service = h.service
  }

// Step 2: Left join RouteHandler -> Services to detect missing or legacy targets.
// Unmatched left rows stay in the result with s.matched == false!
derive Flow.RouteService from Flow.RouteHandler
  left join Services.Service as s on (service == name)

// Top-level 'for each' queries the derived fact set directly.
error BROKEN_OR_LEGACY_SERVICE
  for each r in Flow.RouteService
  where !r.s.matched || r.s.tier == "legacy"
  message "Route '{r.verb} {r.path.unquote()}' targets unavailable or legacy service '{r.service}'."
  why "Point every route to an active, registered service."
  tags "architecture"

// Also flag routes whose handler does not exist at all using a left join.
derive Flow.RouteCheck from Routes.Route
  left join Handlers.Handler as h on (handler == name)

error MISSING_HANDLER
  for each r in Flow.RouteCheck
  where !r.h.matched
  message "Route '{r.verb} {r.path.unquote()}' references unknown handler '{r.handler}'."
  why "Define the handler before wiring it to an HTTP route."
  tags "architecture"

// Step 3: Cycle-safe transitive closure over module dependency edges.
// 'max depth 6' caps BFS traversal at 6 hops; 'depth' holds shortest hop count.
derive Graph.Reachable from Deps.Edge
  transitive on (to == from) as end
  max depth 6

// Detect direct and indirect circular dependencies (A -> B -> ... -> A).
error CIRCULAR_DEPENDENCY
  for each r in Graph.Reachable
  where r.from == r.end.to
  message "Circular dependency from '{r.from}' back to itself ({r.depth} hop(s))."
  why "Break cycles by extracting a shared contract module."
  tags "architecture", "boundaries"

// Detect indirect architectural layer violations: 'domain' must never reach 'infra'.
error LAYER_VIOLATION
  for each r in Graph.Reachable
  where r.layer == "domain" && r.end.target_layer == "infra"
  message "Domain module '{r.from}' reaches infra module '{r.end.to}' in {r.depth} hop(s)."
  why "Keep domain logic free of infrastructure dependencies."
  tags "architecture", "boundaries"

test "flags route pointing to legacy service" {
  file "routes/orders.api" = """GET "/orders" -> ListOrders""";
  file "handlers/orders.handler" = """handler ListOrders service legacy_orders""";
  file "services/legacy.svc" = """service legacy_orders owner platform tier legacy""";
  expect BROKEN_OR_LEGACY_SERVICE at 1
}

test "flags route referencing missing handler" {
  file "routes/orders.api" = """DELETE "/orders" -> DropOrder""";
  file "handlers/orders.handler" = """handler ListOrders service orders""";
  expect MISSING_HANDLER at 1
}

test "flags direct circular dependency" {
  file "deps/self.dep" = """
    edge mod_a -> mod_a layer app target_layer app
  """;
  expect CIRCULAR_DEPENDENCY at 1
}

test "flags indirect domain to infra layer violation" {
  file "deps/layers.dep" = """
    edge order_domain -> order_port layer domain target_layer app
    edge order_port -> sql_repo layer app target_layer infra
  """;
  expect LAYER_VIOLATION at 1
}`;

const routesFile = `// HTTP routes wired to handler names.
GET "/orders" -> ListOrders
POST "/invoices" -> CreateInvoice
DELETE "/cache" -> FlushCache
`;

const handlersFile = `// Handler definitions mapped to owning services.
handler ListOrders service orders
handler CreateInvoice service billing_v1
`;

const servicesFile = `// Service catalog with owner and lifecycle tier.
service orders owner commerce tier active
service billing_v1 owner finance tier legacy
`;

const depsFile = `// Module dependency edges.
// Try removing one edge to watch the cycle or layer violation disappear!
edge auth_core -> token_store layer domain target_layer app
edge token_store -> redis_client layer app target_layer infra

// 3-hop cycle: payments -> ledger -> audit -> payments
edge payments -> ledger layer app target_layer app
edge ledger -> audit layer app target_layer app
edge audit -> payments layer app target_layer app
`;

/** Returns an architecture workspace covering derive joins, left joins, transitive, and max depth. */
export function architectureExampleWorkspace() {
  return {
    definition: architectureRules,
    files: [
      { path: "routes/public.api", text: routesFile },
      { path: "handlers/api.handler", text: handlersFile },
      { path: "services/catalog.svc", text: servicesFile },
      { path: "deps/modules.dep", text: depsFile },
    ],
  };
}
