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

  // Each Route fact pulls three values from other sources declared below:
  fact Route match verb:ident path:str handler:ident {
    // 'exists' returns true when at least one Docs.Doc matches (verb, path).
    has_doc = exists matching Docs.Doc on (verb, path)
    // 'count' returns how many Docs.Doc facts match (verb, path) (0, 1, 2, ...).
    doc_count = count(matching Docs.Doc on (verb, path))
    // 'lookup' pulls the 'team' field from the first matching Owners.Owner
    // (returns empty string "" when no owner matches 'handler').
    owner = lookup(matching Owners.Owner on (handler), team)
  }

  // Reuses all three enriched fields in one rule and diagnostic message.
  warn UNDOCUMENTED_ROUTE
    for each r in Route
    where !r.has_doc
    message "Route '{r.verb} {r.path.unquote()}' (owner: '{r.owner}') has {r.doc_count} doc entries."
    why "Add a matching entry under docs/ for every API route."

  // Empty string from lookup() indicates no Owners.Owner entry was found.
  error UNOWNED_ROUTE
    for each r in Route
    where r.owner == ""
    message "Route '{r.verb} {r.path.unquote()}' has no registered owner for '{r.handler}'."
    why "Assign an owning team so alerts route to the right engineers."
}

// Lookup source 1: API documentation entries joined on (verb, path).
source Docs from "**/docs/*.doc" {
  ignore comments "//"
  fact Doc match verb:ident path:str
}

// Lookup source 2: handler-to-team ownership map joined on (handler).
source Owners from "**/owners/*.own" {
  ignore comments "//"
  fact Owner match handler:ident "->" team:ident
}

// Negative test: matching Doc AND matching Owner exist -> both rules pass.
test "accepts documented and owned route" {
  file "routes/a.api" = """GET "/orders" ListOrders""";
  file "docs/a.doc" = """GET "/orders" """;
  file "owners/a.own" = """ListOrders -> commerce""";
  expect none
}

// Positive test: Owner exists, but no Docs.Doc matches -> UNDOCUMENTED_ROUTE.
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
