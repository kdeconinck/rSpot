// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Real-world JSON config validation showcasing preset json, nested match, lookup/exists, and resolve(). */

const configResolveRules = `// Real-world microservice JSON configuration & placeholder resolution.
// Showcases: preset json, nested 'match' on braces, cross-fact 'exists',
// 'count(matching ...)', 'lookup(...)', recursive 'resolve(...)',
// string helpers (.first, .last, .parts, .part, .replace, .matches),
// and 'format(...)'.

// Shared environment variables used across all service configs.
source Env from "**/env.json" {
  // Built-in JSON preset: keeps strings visible and defines 'json_member'.
  preset json

  // Nested 'match' on balanced 'braces' extracts one fact per key/value pair
  // inside "variables": { ... }.
  fact Variable
    match "\\"variables\\"" ":" braces match (key:str ":" val:str) {
      name = key.unquote()
      value = val.unquote()
    }
}

// Service manifests defining endpoints with {{var}} / \${var} placeholders.
source Services from "**/services/*/config.json" {
  preset json

  fact Service
    match "\\"service\\"" ":" name:str {
      id = name.unquote()
    }

  // Extract every endpoint entry inside "endpoints": { ... }.
  // 'resolve(...)' expands custom \${...} placeholders recursively using
  // Env.Variable! Unmatched route params like {orderId} stay verbatim.
  fact Endpoint
    match "\\"endpoints\\"" ":" braces match (key:str ":" raw_url:str) {
      route_key = key.unquote()
      domain = route_key.first(".")
      action = route_key.last(".")
      depth = route_key.parts(".")
      last_seg = route_key.part(".", -1)
      url = resolve(raw_url.unquote(), matching Env.Variable on (name), value, "\${", "}")
      // 'exists', 'count', and 'lookup' query facts across files and sources.
      // Join keys compare field names, so 'env_key' holds the lookup target.
      // Cross-fact fields run in Findings/Tests; single-file Facts shows local fields.
      env_key = "env"
      has_env = exists matching Env.Variable on (env_key == name)
      domain_endpoints = count(matching Services.Endpoint on (domain))
      env_name = lookup(matching Env.Variable on (env_key == name), value)
      normalized = url.replace("http://", "https://")
      summary = format("{route_key} -> {url}")
    }

  // Verify resolved URLs use HTTPS (wildcard match with '*').
  error INSECURE_ENDPOINT
    for each ep in Endpoint
    where !ep.url.matches("https://*")
    message "Endpoint '{ep.route_key}' resolves to insecure URL '{ep.url}'."
    why "All service endpoints must resolve to HTTPS in deployment configs."
    tags "security", "config"

  // Catch unresolved \${...} placeholders left after recursive expansion.
  error UNRESOLVED_PLACEHOLDER
    for each ep in Endpoint
    where ep.url.includes("\${")
    message "Endpoint '{ep.route_key}' still has an unresolved placeholder in '{ep.url}'."
    why "Define every referenced variable in env.json."
    tags "config"

  // Enforce dotted 'domain.resource.action' naming on endpoint keys.
  warn SHALLOW_ENDPOINT_KEY
    for each ep in Endpoint
    where ep.depth < 3
    message "Key '{ep.route_key}' has {ep.depth} segment(s) (last: '{ep.last_seg}')."
    why "Use at least 'domain.resource.action' so ownership is clear."
    tags "style"

  // Catch overly long numeric timeouts using the 'int' token.
  warn HIGH_TIMEOUT
    forbid "\\"timeout_ms\\"" ":" ms:int
    where ms > 10000
    report ms
    message "Timeout of {ms}ms exceeds the 10000ms gateway limit."
    why "Keep service timeouts below the API gateway deadline."
    tags "reliability"
}

test "recursively expands nested placeholders and keeps route params" {
  file "env.json" = """
    {
      "variables": {
        "env": "prod",
        "base_url": "https://\${env}.api.example.com"
      }
    }
  """;
  file "services/orders/config.json" = """
    {
      "service": "orders",
      "endpoints": {
        "orders.items.get": "\${base_url}/orders/{orderId}"
      }
    }
  """;
  expect none
}

test "flags endpoint resolving to plain HTTP" {
  file "env.json" = """
    {
      "variables": {
        "base_url": "http://internal.example.com"
      }
    }
  """;
  file "services/orders/config.json" = """
    {
      "service": "orders",
      "endpoints": {
        "orders.items.get": "\${base_url}/orders"
      }
    }
  """;
  expect INSECURE_ENDPOINT at 4
}

test "flags unresolved variable placeholder" {
  file "env.json" = """
    {
      "variables": {
        "env": "prod"
      }
    }
  """;
  file "services/billing/config.json" = """
    {
      "service": "billing",
      "endpoints": {
        "billing.charges.create": "https://\${missing_host}/charges"
      }
    }
  """;
  expect UNRESOLVED_PLACEHOLDER at 4
}`;

const envJson = `{
  "variables": {
    "env": "prod",
    "region": "eu-west-1",
    "api_host": "https://\${env}.\${region}.api.acme.dev",
    "legacy_host": "http://legacy.\${region}.acme.dev"
  }
}
`;

const ordersConfig = `{
  "service": "orders",
  "timeout_ms": 5000,
  "endpoints": {
    "orders.items.get": "\${api_host}/orders/{orderId}",
    "orders.legacy.sync": "\${legacy_host}/sync"
  }
}
`;

const billingConfig = `{
  "service": "billing",
  "timeout_ms": 15000,
  "endpoints": {
    "billing.refunds": "\${api_host}/refunds",
    "billing.webhooks.send": "https://\${webhook_host}/hooks"
  }
}
`;

/** Returns a JSON config workspace showcasing presets, nested match, lookup/exists, and resolve(). */
export function configResolveExampleWorkspace() {
  return {
    definition: configResolveRules,
    files: [
      { path: "env.json", text: envJson },
      { path: "services/orders/config.json", text: ordersConfig },
      { path: "services/billing/config.json", text: billingConfig },
    ],
  };
}
