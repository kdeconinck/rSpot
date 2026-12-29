// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating severity levels (error, warn, info) and rule tags for filtering. */

/** Returns a workspace categorizing rules by severity and tags for selective CLI/CI runs. */
export function ruleTagsExampleWorkspace() {
  const definition = `// Feature: Rule severities (error, warn, info) & 'tags'
// Real case: Group rules by concern ('security', 'ci', 'observability',
// 'style') so CI can run '--select tag:security' while editors show hints.
// In the CLI: rspot analyze rules.rspot src --select tag:security --severity warn

source JavaScript from "**/*.js" {
  // Skip // line comments, /*..*/ block comments, and both JS quote styles.
  ignore comments "//", "/*".."*/"
  ignore strings "\\"", "'"

  // 'error' makes 'rspot analyze' exit with code 1.
  // Multiple tags let this rule run under either 'tag:security' or 'tag:ci'.
  error NO_EVAL
    forbid "eval" parens
    message "Avoid dynamic eval() execution."
    why "Dynamic code execution enables script injection."
    tags "security", "ci"

  // 'warn' reports a warning and exits 0 unless an error also occurs.
  warn NO_CONSOLE_LOG
    forbid "console" "." "log" parens
    message "Remove console.log call."
    why "Use the structured logger instead."
    tags "observability", "ci"

  // 'info' reports an informational hint without blocking CI merges.
  info PREFER_CONST
    forbid "var" name:ident "="
    message "Consider 'const' or 'let' instead of 'var {name}'."
    why "Block-scoped declarations prevent accidental hoisting bugs."
    tags "style"
}

// Inline tests verify each rule's pattern regardless of tag/severity filters.
test "flags eval as security error" on JavaScript """
  eval(userInput);
""" expect NO_EVAL at 1

test "flags console.log as observability warning" on JavaScript """
  console.log("debug");
""" expect NO_CONSOLE_LOG at 1

test "flags var as style info" on JavaScript """
  var count = 1;
""" expect PREFER_CONST at 1`;

  return {
    definition,
    files: [
      {
        path: "src/app.js",
        text: `// Try filtering by severity in the Findings toolbar above!
var total = 0;
console.log("loaded");
eval("total = 42");
`,
      },
    ],
  };
}
