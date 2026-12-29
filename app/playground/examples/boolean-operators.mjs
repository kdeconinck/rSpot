// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating short-circuiting boolean operators (!, &&, ||) and precedence. */

/** Returns a workspace enforcing endpoint authentication rules using !, &&, and ||. */
export function booleanOperatorsExampleWorkspace() {
  const definition = `// Feature: Boolean operators ('!', '&&', '||')
// Real case: Guard sensitive API routes by combining auth, path, and HTTP verb checks.
// Precedence (highest to lowest): '!' -> '&&' -> '||'.
// Both '&&' and '||' short-circuit: the right side is skipped once the outcome is known.

source Api from "**/*.api" {
  ignore comments "//"

  fact Endpoint match verb:("GET" | "POST" | "DELETE") path:str chain:("." ident parens)* {
    has_auth = chain contains ".RequireAuth("
    is_admin = path.unquote().startsWith("/admin")
    is_internal = path.unquote().startsWith("/internal")
  }

  // Parentheses override precedence so '||' groups both sensitive prefixes
  // before '&&' requires '!e.has_auth'. Without parentheses, '&&' would bind
  // only to 'e.is_internal', letting unauthenticated '/admin' routes slip through!
  error EXPOSED_PRIVATE_ROUTE
    for each e in Endpoint
    where (e.is_admin || e.is_internal) && !e.has_auth
    message "Sensitive route '{e.verb} {e.path.unquote()}' is missing '.RequireAuth()'."
    why "All admin and internal endpoints must enforce authentication."

  // Combines '!' with '&&' and a grouped '||' check on mutating HTTP verbs.
  warn UNAUTHENTICATED_WRITE
    for each e in Endpoint
    where !e.has_auth && (e.verb == "POST" || e.verb == "DELETE")
    message "Write route '{e.verb} {e.path.unquote()}' lacks '.RequireAuth()'."
    why "Public state-changing endpoints should require authentication or explicit review."
}

// Negative test: '/admin' with .RequireAuth() passes because !e.has_auth is false.
test "allows authenticated admin route" on Api """
  GET "/admin/users".RequireAuth()
""" expect none

// Negative test: unauthenticated GET on a public path passes both rules.
test "allows public read-only route" on Api """
  GET "/health"
""" expect none

// Positive test: '/internal' triggers '||' (true) && '!' (true) -> EXPOSED_PRIVATE_ROUTE.
test "flags unauthenticated internal route" on Api """
  GET "/internal/metrics"
""" expect EXPOSED_PRIVATE_ROUTE at 1

// Positive test: unauthenticated DELETE triggers '!' (true) && '||' (true).
test "flags unauthenticated DELETE route" on Api """
  DELETE "/sessions"
""" expect UNAUTHENTICATED_WRITE at 1`;

  return {
    definition,
    files: [
      {
        path: "routes/gateway.api",
        text: `// Authenticated admin route (passes)
GET "/admin/users".RequireAuth()

// Public read-only route (passes)
GET "/health"

// Missing auth on sensitive prefix ('||' + '&&' + '!')
GET "/internal/metrics"

// Missing auth on mutating verb ('!' + '&&' + '||')
DELETE "/sessions"
`,
      },
    ],
  };
}
