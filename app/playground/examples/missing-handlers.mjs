// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating outer joins with derive ... left join and alias.matched. */

/** Returns a workspace detecting routes referencing missing handlers via derive left join. */
export function missingHandlersExampleWorkspace() {
  const definition = `// Feature: Derived outer joins ('derive ... left join') & '<alias>.matched'
// Real case: Unlike inner 'join', a 'left join' KEEPS unmatched left rows
// and sets '<alias>.matched' to false — ideal for catching broken references
// while keeping full context in a single derived fact set.

// Source 1: registered HTTP routes pointing to handler identifiers.
source Routes from "**/routes/*.api" {
  ignore comments "//"
  fact Route match verb:("GET" | "POST" | "DELETE") path:str "->" handler:ident
}

// Source 2: declared handlers and their owning teams.
source Handlers from "**/handlers/*.handler" {
  ignore comments "//"
  fact Handler match "handler" name:ident "owner" owner:ident
}

// Every Route is emitted once into 'Flow.RouteCheck':
// - When a matching Handler exists, 'h.matched' is true and 'h.owner' is populated.
// - When NO Handler matches, 'h.matched' is false (unmatched fields default to "" / 0).
derive Flow.RouteCheck from Routes.Route
  left join Handlers.Handler as h on (handler == name)

// Query the unmatched rows directly with '!r.h.matched'.
// Diagnostics still anchor on the originating Route file and line.
error MISSING_HANDLER
  for each r in Flow.RouteCheck
  where !r.h.matched
  message "Route '{r.verb} {r.path.unquote()}' references unknown handler '{r.handler}'."
  why "Implement the handler before registering the route."

// Negative test: ListOrders exists in handlers/orders.handler -> h.matched is true.
test "accepts route with matching handler" {
  file "routes/orders.api" = """GET "/orders" -> ListOrders""";
  file "handlers/orders.handler" = """handler ListOrders owner commerce""";
  expect none
}

// Positive test: FlushCache has no matching handler -> h.matched is false.
test "flags route referencing missing handler" {
  file "routes/cache.api" = """DELETE "/cache" -> FlushCache""";
  file "handlers/orders.handler" = """handler ListOrders owner commerce""";
  expect MISSING_HANDLER at 1
}`;

  return {
    definition,
    files: [
      {
        path: "routes/public.api",
        text: `GET "/orders" -> ListOrders
DELETE "/cache" -> FlushCache
`,
      },
      {
        path: "handlers/api.handler",
        text: `handler ListOrders owner commerce
`,
      },
    ],
  };
}
