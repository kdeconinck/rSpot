// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating multi-hop inner joins with derive ... join and top-level for each. */

/** Returns a workspace tracing HTTP routes through handlers to owning services with derive join. */
export function routeToServiceExampleWorkspace() {
  const definition = `// Feature: Derived inner joins ('derive ... join') & chaining 3+ facts
// Real case: Trace HTTP routes -> handlers -> services across three files
// and flag any route that ends up owned by a legacy service tier.

// Source 1: maps HTTP endpoints to handler names.
source Routes from "**/routes/*.api" {
  ignore comments "//"
  fact Route match verb:("GET" | "POST" | "DELETE") path:str "->" handler:ident
}

// Source 2: maps handler names to the service that implements them.
source Handlers from "**/handlers/*.handler" {
  ignore comments "//"
  fact Handler match "handler" name:ident "service" service:ident
}

// Source 3: records each service's owning team and lifecycle tier (active/legacy).
source Services from "**/services/*.svc" {
  ignore comments "//"
  fact Service match "service" name:ident "owner" owner:ident "tier" tier:ident
}

// Step 1: Inner join Routes -> Handlers into a new derived fact set 'Flow.RouteHandler'.
// - 'as h' binds the joined Handler fact so its fields are accessible as 'h.<field>'.
// - 'on (handler == name)' joins fields that have different names on each side.
// - Computed fields inside { ... } promote 'h.service' so Step 2 can join on 'service'.
derive Flow.RouteHandler from Routes.Route
  join Handlers.Handler as h on (handler == name) {
    service = h.service
  }

// Step 2: Chain Flow.RouteHandler -> Services (rSpot runs derives in topological order).
// The resulting fact keeps original Route fields plus 'h.*' and 's.*'.
derive Flow.RouteService from Flow.RouteHandler
  join Services.Service as s on (service == name)

// Top-level 'for each' queries the derived fact set.
// Even after two joins, diagnostics still anchor on the originating Route file and line!
error ROUTE_ON_LEGACY_SERVICE
  for each r in Flow.RouteService
  where r.s.tier == "legacy"
  message "Route '{r.verb} {r.path.unquote()}' runs on legacy service '{r.service}' ({r.s.owner})."
  why "Migrate routes off legacy services before deprecation."

// Negative test: ListOrders -> orders -> tier active passes the 'where' guard.
test "allows route pointing to active service" {
  file "routes/orders.api" = """GET "/orders" -> ListOrders""";
  file "handlers/orders.handler" = """handler ListOrders service orders""";
  file "services/orders.svc" = """service orders owner commerce tier active""";
  expect none
}

// Positive test: CreateInvoice -> billing_v1 -> tier legacy triggers on route line 1.
test "flags route pointing to legacy service" {
  file "routes/invoices.api" = """POST "/invoices" -> CreateInvoice""";
  file "handlers/billing.handler" = """handler CreateInvoice service billing_v1""";
  file "services/billing.svc" = """service billing_v1 owner finance tier legacy""";
  expect ROUTE_ON_LEGACY_SERVICE at 1
}`;

  return {
    definition,
    files: [
      {
        path: "routes/public.api",
        text: `GET "/orders" -> ListOrders
POST "/invoices" -> CreateInvoice
`,
      },
      {
        path: "handlers/api.handler",
        text: `handler ListOrders service orders
handler CreateInvoice service billing_v1
`,
      },
      {
        path: "services/catalog.svc",
        text: `service orders owner commerce tier active
service billing_v1 owner finance tier legacy
`,
      },
    ],
  };
}
