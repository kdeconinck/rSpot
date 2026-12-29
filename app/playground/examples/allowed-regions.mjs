// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating set membership checks with in (...) and not in (...). */

/** Returns a workspace allowlisting deployment regions and blocking risky log levels. */
export function allowedRegionsExampleWorkspace() {
  const definition = `// Feature: Set membership operators ('in (...)' and 'not in (...)')
// Real case: Enforce approved cloud regions and block overly verbose log
// levels in production deployment manifests using clean allow/denylists.

source Manifest from "**/*.cfg" {
  ignore comments "#"

  // 'not in (...)' enforces an explicit allowlist of approved regions.
  error DISALLOWED_REGION
    forbid "region" "=" region:str
    where region.unquote() not in ("eu-west-1", "eu-central-1", "us-east-1")
    message "Region {region} is not on the approved deployment list."
    why "Data residency rules limit deployments to approved regions."

  // 'in (...)' enforces a denylist of overly noisy production log levels.
  warn NOISY_LOG_LEVEL
    forbid "log_level" "=" level:str
    where level.unquote().lower() in ("trace", "debug")
    message "Log level {level} is too verbose for production."
    why "Debug and trace logs inflate storage costs and may leak sensitive data."
}

test "allows approved EU region" on Manifest """
  region = "eu-west-1"
""" expect none

test "flags unapproved region" on Manifest """
  region = "ap-south-9"
""" expect DISALLOWED_REGION at 1

test "flags trace log level regardless of casing" on Manifest """
  log_level = "TRACE"
""" expect NOISY_LOG_LEVEL at 1`;

  return {
    definition,
    files: [
      {
        path: "deploy/prod.cfg",
        text: `# Production deployment manifest
region = "eu-west-1"
log_level = "info"

# Staging override accidentally copied into prod:
region = "us-west-2"
log_level = "Debug"
`,
      },
    ],
  };
}
