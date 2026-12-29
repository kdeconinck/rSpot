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
  // Keeps JSON string literals as tokens so keys and URL values can be inspected.
  preset json

  // Nested 'match' emits one Endpoint fact per key:value entry inside "endpoints".
  fact Endpoint
    match "\\"endpoints\\"" ":" braces match (key:str ":" value:str) {
      // Strip quotes and surrounding whitespace, then lowercase for comparisons.
      clean_key = key.unquote().trim().lower()
      // Split dotted segments without writing regexes:
      domain = clean_key.first(".")     // text before the first '.'
      action = clean_key.last(".")      // text after the last '.'
      segments = clean_key.parts(".")   // integer count of '.'-separated parts
      resource = clean_key.part(".", 1) // 0-based segment (1 = middle part)
      last_seg = clean_key.part(".", -1)// negative index counts from the end
      // Validate and normalize URL values:
      url = value.unquote().trim()
      suggested = url.replace("http://", "https://")
      is_https = url.matches("https://*") // glob match on strings
      has_trailing_slash = url.endsWith("/")
    }

  // Requires at least 3 dotted segments (domain.resource.action).
  warn SHALLOW_KEY
    for each ep in Endpoint
    where ep.segments < 3
    message "Key '{ep.clean_key}' has {ep.segments} segment(s) (last: '{ep.last_seg}')."
    why "Use 'domain.resource.action' so ownership stays clear."

  // Flags non-HTTPS URLs and prints the auto-suggested replacement URL.
  error INSECURE_URL
    for each ep in Endpoint
    where !ep.is_https
    message "'{ep.clean_key}' uses '{ep.url}' — switch to '{ep.suggested}'."
    why "All external endpoints must use HTTPS."

  // Reports trailing slashes along with the character length via '.length()'.
  info TRAILING_SLASH
    for each ep in Endpoint
    where ep.has_trailing_slash
    message "Remove trailing '/' from '{ep.clean_key}' ({ep.url.length()} chars)."
    why "Consistent URL formatting avoids double-slash bugs when joining paths."
}

// Negative test: 3 segments + HTTPS + no trailing slash passes every rule.
test "accepts 3-segment key with HTTPS URL" on Config """
  { "endpoints": { "orders.items.list": "https://api.acme.dev/items" } }
""" expect none

// Positive test: 'billing.refunds' has only 2 segments (< 3).
test "flags 2-segment key" on Config """
  { "endpoints": { "billing.refunds": "https://api.acme.dev/refunds" } }
""" expect SHALLOW_KEY at 1

// Positive test: 'http://' fails 'url.matches("https://*")'.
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
