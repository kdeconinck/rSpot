// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating the positional within relation and parent.* field access. */

/** Returns a workspace flagging shared helper calls placed inside allow policy blocks. */
export function helpersInAllowExampleWorkspace() {
  const definition = `// Feature: Positional 'within' relation & 'parent.<field>' access
// Real case: Discourage calling shared mutable helpers directly inside
// 'allow' decision blocks, and name the enclosing block in the message.

source Policy from "**/*.policy" {
  // Skip // comments so commented-out blocks or calls are ignored.
  ignore comments "//"

  // Outer enclosing block: balanced 'braces' captures the entire allow body span.
  fact AllowBlock match "allow" name:ident braces
  // Inner call to check whether it falls inside an AllowBlock span.
  fact SharedCall match "shared" "." name:ident
}

// 'within' matches when the left fact's span sits inside the right fact's
// span in the same file. On 'forbid ... within', 'parent.<field>' exposes
// fields and metadata (like 'parent.name' and 'parent.line') from the
// innermost enclosing AllowBlock!
warn SHARED_IN_ALLOW
  forbid Policy.SharedCall within Policy.AllowBlock
  message "Call 'shared.{name}' inside allow '{parent.name}' (starts at line {parent.line})."
  why "Keep allow decisions self-contained and easy to audit."

// Positive test: 'shared.legacy_check' sits inside the 'allow refund { ... }' span.
test "flags shared helper inside allow block" {
  file "policies/pay.policy" = """
    allow refund {
      shared.legacy_check
    }
  """;
  expect SHARED_IN_ALLOW at 2
}

// Negative test: 'helper validate' is not an AllowBlock, so 'within' does not match.
test "allows shared helper outside allow blocks" {
  file "policies/pay.policy" = """
    helper validate {
      shared.legacy_check
    }
  """;
  expect none
}`;

  return {
    definition,
    files: [
      {
        path: "policies/billing.policy",
        text: `// Outside allow blocks: permitted.
helper preflight {
  shared.tenant_lookup
}

// Inside an allow block: flagged with parent.name == 'approve_refund'.
allow approve_refund {
  shared.legacy_override
}
`,
      },
    ],
  };
}
