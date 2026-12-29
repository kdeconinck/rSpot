// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating recursive placeholder expansion with resolve(). */

/** Returns a workspace recursively resolving ${var} config URLs while keeping {orderId} params. */
export function expandPlaceholdersExampleWorkspace() {
  const definition = `// Feature: Recursive placeholder expansion ('resolve(...)')
// Real case: Expand nested \${env} and \${host} placeholders across JSON
// configs before checking HTTPS or missing variables.
// Unmatched holes like {orderId} stay verbatim (and cycles are caught!).
// Note: Cross-fact fields run in Findings/Tests; single-file Facts shows local fields.

// Lookup table source: collects key/value pairs inside "variables": { ... }.
source Env from "**/env.json" {
  preset json
  fact Variable
    match "\\"variables\\"" ":" braces match (key:str ":" val:str) {
      // Unquote both sides so 'name' matches placeholder text and 'value' expands cleanly.
      name = key.unquote()
      value = val.unquote()
    }
}

source Services from "**/services/*/config.json" {
  preset json
  fact Endpoint
    match "\\"endpoints\\"" ":" braces match (key:str ":" raw_url:str) {
      route_key = key.unquote()
      // Recursively replaces \${name} with Env.Variable.value until no known
      // placeholder remains (e.g. \${host} -> https://\${env}.api -> https://prod.api).
      // Arguments: (input, matching Target on (keyField), valueField, open, close).
      // Default delimiters are "{" and "}"; here we pass "\${" and "}" explicitly.
      url = resolve(raw_url.unquote(), matching Env.Variable on (name), value, "\${", "}")
    }

  // Runs against the RESOLVED URL, so http:// inherited from env.json is still caught!
  error INSECURE_RESOLVED_URL
    for each ep in Endpoint
    where !ep.url.matches("https://*")
    message "'{ep.route_key}' resolves to insecure URL '{ep.url}'."
    why "Every service endpoint must resolve to HTTPS."

  // Any "\${" left after expansion means a referenced variable is missing from env.json.
  error UNRESOLVED_VARIABLE
    for each ep in Endpoint
    where ep.url.includes("\${")
    message "'{ep.route_key}' still contains an unresolved placeholder in '{ep.url}'."
    why "Define every referenced variable in env.json."
}

// Negative test: two-hop expansion yields https://prod.api.acme.dev/orders/{orderId}.
// Note '{orderId}' uses single braces, so custom "\${".."}" leaves it untouched.
test "expands nested variables recursively and preserves route params" {
  file "env.json" = """
    { "variables": { "env": "prod", "host": "https://\${env}.api.acme.dev" } }
  """;
  file "services/orders/config.json" = """
    { "endpoints": { "orders.get": "\${host}/orders/{orderId}" } }
  """;
  expect none
}

// Positive test: \${host} resolves to http://..., failing the HTTPS glob check.
test "flags endpoint resolving to HTTP" {
  file "env.json" = """
    { "variables": { "host": "http://legacy.acme.dev" } }
  """;
  file "services/orders/config.json" = """
    { "endpoints": { "orders.sync": "\${host}/sync" } }
  """;
  expect INSECURE_RESOLVED_URL at 1
}

// Positive test: \${missing_host} stays verbatim, triggering UNRESOLVED_VARIABLE.
test "flags undefined placeholder" {
  file "env.json" = """{ "variables": {} }""";
  file "services/billing/config.json" = """
    { "endpoints": { "billing.hook": "https://\${missing_host}/hooks" } }
  """;
  expect UNRESOLVED_VARIABLE at 1
}`;

  return {
    definition,
    files: [
      {
        path: "env.json",
        text: `{
  "variables": {
    "env": "prod",
    "region": "eu-west-1",
    "api_host": "https://\${env}.\${region}.api.acme.dev",
    "legacy_host": "http://legacy.\${region}.acme.dev"
  }
}
`,
      },
      {
        path: "services/orders/config.json",
        text: `{
  "endpoints": {
    "orders.get": "\${api_host}/orders/{orderId}",
    "orders.legacy": "\${legacy_host}/sync",
    "orders.hook": "https://\${webhook_host}/hooks"
  }
}
`,
      },
    ],
  };
}
