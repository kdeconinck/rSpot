// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating all six comparison operators (==, !=, <, <=, >, >=). */

/** Returns a workspace enforcing service config thresholds with equality and ordering comparisons. */
export function comparisonOperatorsExampleWorkspace() {
  const definition = `// Feature: Comparison operators ('==', '!=', '<', '<=', '>', '>=')
// Real case: Validate service resilience settings in configuration files.
// Captures matched by 'int' compare numerically with '<', '<=', '>', '>=',
// while preserving raw text (e.g. "007") for '==', '!=', and messages.

source ServiceConfig from "**/*.cfg" {
  ignore comments "#"

  // '==' checks exact text equality after unquoting.
  error DEV_ENV_IN_PROD
    forbid "env" "=" value:str
    where value.unquote() == "dev"
    message "Environment cannot be {value} in production configs."
    why "Production configs must never point at development environments."

  // '!=' flags any value that differs from the expected string.
  warn NON_STRICT_MODE
    forbid "mode" "=" value:str
    where value.unquote() != "strict"
    message "Mode {value} should be \\"strict\\" for production safety."
    why "Strict mode rejects malformed requests instead of guessing defaults."

  // '<' compares integer captures numerically (strictly less than).
  warn TOO_FEW_RETRIES
    forbid "retries" "=" n:int
    where n < 1
    message "Retries ({n}) must be at least 1."
    why "Transient network blips should be retried at least once."

  // '<=' flags values at or below a minimum safe threshold (inclusive).
  warn BACKOFF_TOO_SHORT
    forbid "backoff_ms" "=" ms:int
    where ms <= 50
    message "Backoff ({ms}ms) must be greater than 50ms."
    why "Very short backoffs can amplify retry storms against busy services."

  // '>' compares integer captures numerically (strictly greater than).
  warn TIMEOUT_TOO_HIGH
    forbid "timeout_ms" "=" ms:int
    where ms > 5000
    message "Timeout ({ms}ms) exceeds the 5000ms limit."
    why "Long timeouts can tie up worker threads during downstream outages."

  // '>=' flags values at or above an upper limit (inclusive).
  error TOO_MANY_WORKERS
    forbid "workers" "=" n:int
    where n >= 64
    message "Worker count ({n}) must stay below 64 per instance."
    why "Oversized pools starve database connections across replicas."
}

// Negative test: every value stays safely within bounds.
test "accepts compliant production config" on ServiceConfig """
  env = "prod"
  mode = "strict"
  retries = 3
  backoff_ms = 200
  timeout_ms = 2000
  workers = 16
""" expect none

// Positive test: leading zeros still compare numerically (009 < 10 -> 000 < 1).
test "flags numeric retry count with leading zeros" on ServiceConfig """
  retries = 000
""" expect TOO_FEW_RETRIES at 1

// Positive test: inclusive '<=' catches the exact boundary value 50.
test "flags backoff at inclusive lower bound" on ServiceConfig """
  backoff_ms = 50
""" expect BACKOFF_TOO_SHORT at 1

// Positive test: inclusive '>=' catches the exact boundary value 64.
test "flags worker count at inclusive upper bound" on ServiceConfig """
  workers = 64
""" expect TOO_MANY_WORKERS at 1`;

  return {
    definition,
    files: [
      {
        path: "config/payments.cfg",
        text: `# Production service resilience settings
env = "dev"
mode = "permissive"
retries = 0
backoff_ms = 50
timeout_ms = 8000
workers = 64
`,
      },
    ],
  };
}
