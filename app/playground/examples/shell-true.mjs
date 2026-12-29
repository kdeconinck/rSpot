// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating flat skip (...) and why balanced groups are safer across lines. */

/** Returns a workspace showing flat skip matching for single-line security flags. */
export function shellTrueExampleWorkspace() {
  const definition = `// Feature: Flat skip ('...') wildcard inside patterns
// Real case: Flag dangerous keyword flags like 'shell=True' or
// 'verify=False' regardless of how many arguments precede them.
// Gotcha: '...' does NOT balance parentheses! If a call spans multiple
// lines without a closing anchor, prefer balanced 'parens' + 'contains'.

source Python from "**/*.py" {
  // Skip # comments and Python string literals before matching calls.
  preset python

  // Approach 1 — Flat skip '...':
  // Matches 'subprocess.run(' or 'subprocess.Popen(', skips any number of
  // tokens with '...', and stops at 'shell = True'.
  // Works cleanly for single-line calls, though '...' does not respect ')'.
  error SHELL_TRUE_CALL
    forbid "subprocess" "." fn:("run" | "Popen") "(" ... "shell" "=" "True"
    message "Unsafe subprocess.{fn}(..., shell=True) call."
    why "Pass an argument list instead of invoking a shell."

  // Approach 2 — Balanced 'parens' + 'contains' (safer across lines):
  // Captures the entire balanced argument list into 'args', then searches
  // ONLY inside those parentheses so it can never bleed into the next call.
  error INSECURE_TLS
    forbid "requests" "." fn:("get" | "post") args:parens
    where args contains ("verify" "=" "False")
    message "Disabled TLS verification in requests.{fn}(...)."
    why "Never skip TLS certificate verification in production code."
}

// Positive test: '...' skips '"ls -la", capture_output=True,'.
test "flags subprocess.run with shell=True" on Python """
  subprocess.run("ls -la", capture_output=True, shell=True)
""" expect SHELL_TRUE_CALL at 1

// Negative test: no 'shell=True' argument is present.
test "allows safe subprocess.run call" on Python """
  subprocess.run(["ls", "-la"], check=True)
""" expect none

// Positive test: balanced 'parens' safely handles multi-line argument lists.
test "flags multi-line requests.get with verify=False" on Python """
  requests.get(
      "https://api.example.com",
      verify=False,
  )
""" expect INSECURE_TLS at 1`;

  return {
    definition,
    files: [
      {
        path: "src/runner.py",
        text: `import requests
import subprocess

# Safe: argument list, no shell spawned.
subprocess.run(["git", "status"], check=True)

# Flagged via flat skip '...' (any arguments before shell=True):
subprocess.run("echo hello", text=True, shell=True)

# Flagged safely across multiple lines via balanced 'parens' + 'contains':
requests.get(
    "https://internal.example.com/data",
    timeout=5,
    verify=False,
)
`,
      },
    ],
  };
}
