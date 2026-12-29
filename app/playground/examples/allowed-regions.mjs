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
  // Skip # comments so commented-out examples never trigger manifest errors.
  ignore comments "#"

  // Allowlist with 'not in (...)':
  // Strips quotes via '.unquote()' before comparing against the approved region set.
  // Fails if the value is anything other than the three listed regions.
  error DISALLOWED_REGION
    forbid "region" "=" region:str
    where region.unquote() not in ("eu-west-1", "eu-central-1", "us-east-1")
    message "Region {region} is not on the approved deployment list."
    why "Data residency rules limit deployments to approved regions."

  // Denylist with 'in (...)':
  // Normalizes casing with '.lower()' so "TRACE", "Trace", and "trace" all match.
  warn NOISY_LOG_LEVEL
    forbid "log_level" "=" level:str
    where level.unquote().lower() in ("trace", "debug")
    message "Log level {level} is too verbose for production."
    why "Debug and trace logs inflate storage costs and may leak sensitive data."
}

// Negative test: "eu-west-1" is in the approved region allowlist.
test "allows approved EU region" on Manifest """
  region = "eu-west-1"
""" expect none

// Positive test: "ap-south-9" is not in the allowlist -> error on line 1.
test "flags unapproved region" on Manifest """
  region = "ap-south-9"
""" expect DISALLOWED_REGION at 1

// Positive test: '.lower()' normalizes "TRACE" -> "trace", matching the denylist.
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
