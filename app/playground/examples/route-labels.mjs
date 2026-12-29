// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating string concatenation (+), format(), and escaped {{braces}}. */

/** Returns a workspace building human-readable route labels and escaped template messages. */
export function routeLabelsExampleWorkspace() {
  const definition = `// Feature: String concatenation ('+'), format(), and escaped {{braces}}
// Real case: Build normalized API route labels (e.g. "GET /v1/orders")
// inside computed fields and render literal braces cleanly in messages.

source Api from "**/*.api" {
  ignore comments "//"

  fact Route
    match verb:("GET" | "POST" | "DELETE") path:str version:str {
      // '+' concatenates two strings (and fails loudly on non-strings).
      label = verb + " " + path.unquote()
      // 'format(...)' evaluates {expr} placeholders at compile-checked positions.
      // Plain strings keep {routeParams} literal without altering them!
      versioned = format("{verb} /{version.unquote()}{path.unquote()}")
      raw_template = "/items/{id}"
    }

  warn UNVERSIONED_ROUTE
    for each r in Route
    where r.version.unquote() == ""
    // Double braces {{ and }} render literal '{' and '}' in messages.
    message "Route '{r.label}' needs a version prefix (example: {{v1}})."
    why "Versioned routes allow safe API evolution for clients."

  info DEBUG_ENDPOINT
    for each r in Route
    where r.path.unquote().startsWith("/debug")
    message "Review debug route '{r.versioned}' before release."
    why "Keep internal diagnostic endpoints out of public APIs."
}

test "accepts versioned public route" on Api """
  GET "/orders/{id}" "v1"
""" expect none

test "flags route with empty version string" on Api """
  POST "/invoices" ""
""" expect UNVERSIONED_ROUTE at 1`;

  return {
    definition,
    files: [
      {
        path: "routes/catalog.api",
        text: `// Clean versioned route (preserves literal {id} route parameter).
GET "/orders/{id}" "v1"

// Missing version string:
POST "/invoices" ""

// Debug route formatted via format():
GET "/debug/cache" "v1"
`,
      },
    ],
  };
}
