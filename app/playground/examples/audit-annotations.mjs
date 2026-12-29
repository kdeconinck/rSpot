// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating positional same line as and adjacent to relations. */

/** Returns a workspace keeping debug flags off permit lines and audit notes next to allow rules. */
export function auditAnnotationsExampleWorkspace() {
  const definition = `// Feature: Positional 'same line as' and 'adjacent to' relations
// Real case: Forbid putting 'debug_mode' on the same line as a 'permit'
// statement, and require an '@audit' note immediately next to every allow.

source Policy from "**/*.policy" {
  ignore comments "//"
  ignore strings "\\""

  fact Permit match "permit" target:ident
  fact DebugFlag match "debug_mode"
  fact Allow match "allow" name:ident braces
  fact AuditNote match "@audit" reason:str
}

// 'same line as' matches when two facts' line ranges overlap in the same file.
error DEBUG_ON_PERMIT_LINE
  forbid Policy.Permit same line as Policy.DebugFlag
  message "Do not combine 'debug_mode' with 'permit {target}' on one line."
  why "Keep debug switches separate from authorization decisions."

// 'adjacent to' matches when one fact ends on the line immediately before
// the other starts (end_line + 1 == line, in either order).
warn ALLOW_NEEDS_AUDIT
  require Policy.Allow adjacent to Policy.AuditNote
  message "Allow rule '{name}' needs an '@audit' annotation on an adjacent line."
  why "Every allow decision requires a compliance note right next to it."

test "accepts audited allow rule" {
  file "policies/ok.policy" = """
    @audit "Standard read access"
    allow member_read {
      permit member
    }
  """;
  expect none
}

test "flags debug_mode on permit line" {
  file "policies/debug.policy" = """
    @audit "Temp rule"
    allow test_access {
      permit guest debug_mode
    }
  """;
  expect DEBUG_ON_PERMIT_LINE at 3
}

test "flags allow without adjacent audit note" {
  file "policies/missing.policy" = """
    allow admin_export {
      permit admin
    }
  """;
  expect ALLOW_NEEDS_AUDIT at 1
}`;

  return {
    definition,
    files: [
      {
        path: "policies/access.policy",
        text: `@audit "Authenticated customer read"
allow customer_read {
  permit customer
}

// Missing @audit on line immediately above:
allow admin_impersonate {
  permit admin debug_mode
}
`,
      },
    ],
  };
}
