// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating cross-fact exists, count, and lookup computed fields. */

/** Returns a workspace enriching routes with owner, doc status, and sibling counts across files. */
export function enrichEndpointsExampleWorkspace() {
  const definition = `// Feature: Cross-fact computed fields ('exists', 'count', 'lookup')
// Real case: Enrich each API route with metadata from separate Docs and
// Owners files — without writing a separate top-level join rule.
// Note: Cross-fact fields run in Findings/Tests; single-file Facts shows local fields.

source Routes from "**/routes/*.api" {
  ignore comments "//"
  fact Route match verb:ident path:str handler:ident {
    // 'exists' returns true when at least one matching fact exists.
    has_doc = exists matching Docs.Doc on (verb, path)
    // 'count' returns how many facts match the relation.
    doc_count = count(matching Docs.Doc on (verb, path))
    // 'lookup' returns one field from the first matching fact ("" if absent).
    owner = lookup(matching Owners.Owner on (handler), team)
  }

  warn UNDOCUMENTED_ROUTE
    for each r in Route
    where !r.has_doc
    message "Route '{r.verb} {r.path.unquote()}' (owner: '{r.owner}') has {r.doc_count} doc entries."
    why "Add a matching entry under docs/ for every API route."

  error UNOWNED_ROUTE
    for each r in Route
    where r.owner == ""
    message "Route '{r.verb} {r.path.unquote()}' has no registered owner for '{r.handler}'."
    why "Assign an owning team so alerts route to the right engineers."
}

source Docs from "**/docs/*.doc" {
  ignore comments "//"
  fact Doc match verb:ident path:str
}

source Owners from "**/owners/*.own" {
  ignore comments "//"
  fact Owner match handler:ident "->" team:ident
}

test "accepts documented and owned route" {
  file "routes/a.api" = """GET "/orders" ListOrders""";
  file "docs/a.doc" = """GET "/orders" """;
  file "owners/a.own" = """ListOrders -> commerce""";
  expect none
}

test "flags route missing documentation" {
  file "routes/a.api" = """POST "/refunds" CreateRefund""";
  file "owners/a.own" = """CreateRefund -> billing""";
  expect UNDOCUMENTED_ROUTE at 1
}`;

  return {
    definition,
    files: [
      {
        path: "routes/api.api",
        text: `GET "/orders" ListOrders
POST "/refunds" CreateRefund
DELETE "/cache" FlushCache
`,
      },
      {
        path: "docs/api.doc",
        text: `GET "/orders"
DELETE "/cache"
`,
      },
      {
        path: "owners/teams.own",
        text: `ListOrders -> commerce
CreateRefund -> billing
`,
      },
    ],
  };
}
