// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating reusable and recursive pattern declarations. */

/** Returns a workspace matching arbitrarily nested dotted names with reusable patterns. */
export function nestedCallsExampleWorkspace() {
  const definition = `// Feature: Reusable and recursive 'pattern' declarations
// Real case: Ban wildcard imports and unsafe legacy API calls regardless
// of how deeply their module path is nested (e.g. a.b or a.b.c.d).

source Python from "**/*.py" {
  preset python

  // A reusable pattern can reference itself recursively.
  // Here 'dotted_name' matches 'os', 'os.path', or 'acme.billing.tax.v2'.
  pattern dotted_name = ident ("." dotted_name)?

  // Reusable alternation keeps rule bodies concise and readable.
  pattern unsafe_exec = "eval" | "exec"

  warn NO_WILDCARD_IMPORT
    forbid "from" mod:dotted_name "import" "*"
    message "Avoid wildcard import from '{mod}'."
    why "Explicit imports make symbol origins clear to readers and linters."

  error NO_LEGACY_IMPORT
    forbid "from" mod:dotted_name "import" ident
    where mod.startsWith("legacy.")
    message "Module '{mod}' is deprecated."
    why "Migrate callers off the legacy.* namespace before v3."

  error NO_DYNAMIC_EXEC
    forbid fn:unsafe_exec parens
    message "Avoid dynamic call '{fn}(...)'."
    why "Use structured parsing instead of executing arbitrary code."
}

test "flags deeply nested wildcard import" on Python """
  from acme.billing.tax.rules import *
""" expect NO_WILDCARD_IMPORT at 1

test "flags deprecated nested namespace" on Python """
  from legacy.payments.v1 import charge
""" expect NO_LEGACY_IMPORT at 1

test "allows explicit modern import" on Python """
  from acme.payments.v2 import charge
""" expect none`;

  return {
    definition,
    files: [
      {
        path: "src/billing.py",
        text: `from acme.billing.tax.rules import *
from legacy.payments.v1 import charge
from acme.payments.v2 import refund

def run(expr):
    return eval(expr)
`,
      },
    ],
  };
}
