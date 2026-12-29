// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating rSpot's built-in string helper methods on config keys and URLs. */

/** Returns a workspace enforcing hierarchical config key naming and URL hygiene. */
export function endpointNamingExampleWorkspace() {
  const definition = `// Feature: String helper methods
// (.unquote, .trim, .lower, .startsWith, .endsWith, .compact, .first,
//  .last, .parts, .part, .includes, .length, .replace, .matches)
// Real case: Enforce dotted 'domain.resource.action' config keys and
// normalize/validate service URLs in JSON configuration files.

source Config from "**/*.json" {
  preset json

  fact Endpoint
    match "\\"endpoints\\"" ":" braces match (key:str ":" value:str) {
      // Strip quotes and whitespace, then lowercase for comparisons.
      clean_key = key.unquote().trim().lower()
      // Split dotted segments without writing regexes:
      domain = clean_key.first(".")
      action = clean_key.last(".")
      segments = clean_key.parts(".")
      resource = clean_key.part(".", 1)
      last_seg = clean_key.part(".", -1)
      // Validate and normalize URL values:
      url = value.unquote().trim()
      suggested = url.replace("http://", "https://")
      is_https = url.matches("https://*")
      has_trailing_slash = url.endsWith("/")
    }

  warn SHALLOW_KEY
    for each ep in Endpoint
    where ep.segments < 3
    message "Key '{ep.clean_key}' has {ep.segments} segment(s) (last: '{ep.last_seg}')."
    why "Use 'domain.resource.action' so ownership stays clear."

  error INSECURE_URL
    for each ep in Endpoint
    where !ep.is_https
    message "'{ep.clean_key}' uses '{ep.url}' — switch to '{ep.suggested}'."
    why "All external endpoints must use HTTPS."

  info TRAILING_SLASH
    for each ep in Endpoint
    where ep.has_trailing_slash
    message "Remove trailing '/' from '{ep.clean_key}' ({ep.url.length()} chars)."
    why "Consistent URL formatting avoids double-slash bugs when joining paths."
}

test "accepts 3-segment key with HTTPS URL" on Config """
  { "endpoints": { "orders.items.list": "https://api.acme.dev/items" } }
""" expect none

test "flags 2-segment key" on Config """
  { "endpoints": { "billing.refunds": "https://api.acme.dev/refunds" } }
""" expect SHALLOW_KEY at 1

test "flags plain HTTP URL" on Config """
  { "endpoints": { "orders.items.list": "http://api.acme.dev/items" } }
""" expect INSECURE_URL at 1`;

  return {
    definition,
    files: [
      {
        path: "config/endpoints.json",
        text: `{
  "endpoints": {
    "orders.items.list": "https://api.acme.dev/items",
    "billing.refunds": "https://api.acme.dev/refunds",
    "legacy.sync.run": "http://legacy.acme.dev/sync",
    "users.profile.get": "https://api.acme.dev/profile/"
  }
}
`,
      },
    ],
  };
}
