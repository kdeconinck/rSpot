// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating unless exception clauses (expression, matching, positional). */

/** Returns a workspace enforcing API docs while exempting OPTIONS, waivers, and generated blocks. */
export function ruleExemptionsExampleWorkspace() {
  const definition = `// Feature: Join exceptions with 'unless'
// (expression, 'unless matching', and positional 'unless within')
// Real case: Require OpenAPI documentation for every endpoint EXCEPT
// OPTIONS preflight routes, explicitly waived paths, or generated blocks.

source Api from "**/*.api" {
  ignore comments "//"
  fact Endpoint match verb:ident path:str
  fact GeneratedBlock match "generated" braces
}

source Docs from "**/*.doc" {
  ignore comments "//"
  fact Doc match verb:ident path:str
}

source Waivers from "**/*.waiver" {
  ignore comments "//"
  fact Waiver match "waive" path:str
}

// A left fact matching ANY 'unless' clause is exempted from the rule.
error UNDOCUMENTED_ENDPOINT
  require Api.Endpoint matching Docs.Doc on (verb, path)
  unless verb == "OPTIONS"
  unless matching Waivers.Waiver on (path)
  unless within Api.GeneratedBlock
  message "Endpoint '{verb} {path.unquote()}' is missing documentation."
  why "Every public endpoint needs docs, a waiver, or a generated marker."

test "exempts OPTIONS preflight endpoints" {
  file "routes/a.api" = """OPTIONS "/orders" """;
  expect none
}

test "exempts explicitly waived endpoints" {
  file "routes/a.api" = """GET "/legacy" """;
  file "docs/waivers.waiver" = """waive "/legacy" """;
  expect none
}

test "exempts endpoints inside generated blocks" {
  file "routes/a.api" = """
    generated {
      GET "/internal"
    }
  """;
  expect none
}

test "flags undocumented endpoint with no exemption" {
  file "routes/a.api" = """POST "/payments" """;
  expect UNDOCUMENTED_ENDPOINT at 1
}`;

  return {
    definition,
    files: [
      {
        path: "routes/orders.api",
        text: `GET "/orders"
OPTIONS "/orders"
GET "/legacy-export"
POST "/refunds"

generated {
  GET "/schema"
}
`,
      },
      {
        path: "docs/orders.doc",
        text: `GET "/orders"
`,
      },
      {
        path: "docs/waivers.waiver",
        text: `waive "/legacy-export"
`,
      },
    ],
  };
}
