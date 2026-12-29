// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating all seven built-in token classes. */

/** Returns a workspace showcasing ident, int, str, newline, parens, braces, and brackets. */
export function timeoutLimitsExampleWorkspace() {
  const definition = `// Feature: Built-in token classes
// (ident, int, str, newline, parens, braces, brackets)
// Real case: Audit HTTP client config files for excessive timeouts,
// empty bracketed tags, and missing section bodies.

source Config from "**/*.conf" {
  // Skip # comments so documentation lines never trigger config rules.
  ignore comments "#"

  // 'ident' matches an identifier (e.g. billing); 'int' matches a numeric integer.
  // Numeric comparisons like 'ms > 5000' compare integer values, not text order.
  warn TIMEOUT_TOO_HIGH
    forbid "timeout" "=" name:ident ms:int
    where ms > 5000
    message "Timeout '{name}' is {ms}ms (max 5000ms)."
    why "Slow upstream timeouts can exhaust worker pools."

  // 'str' captures a quoted string token; 'newline' anchors the end of the line
  // so this rule matches only a standalone 'note "..."' entry.
  warn TODO_NOTE
    forbid "note" str newline
    message "Remove temporary note before shipping."
    why "Release configs should not carry scratch notes."

  // 'brackets' matches a balanced [...] group even if it spans lines.
  // '.compact()' removes whitespace so '[  ]' and '[]' both normalize to "[]".
  error EMPTY_TAGS
    forbid tags:brackets
    where tags.compact() == "[]"
    message "Tag list {tags} cannot be empty."
    why "Every service config needs at least one ownership tag."

  // 'parens' matches balanced (...); 'braces' matches balanced {...}.
  // Flags 'retry (...) {}' when the body contains nothing after stripping spaces.
  info EMPTY_RETRY_POLICY
    forbid "retry" parens body:braces
    where body.compact() == "{}"
    message "Empty retry block {body} uses implicit defaults."
    why "Declare explicit backoff limits for predictability."
}

// Positive test: numeric check 12000 > 5000 triggers TIMEOUT_TOO_HIGH.
test "flags integer timeout over limit" on Config """
  timeout = billing 12000
""" expect TIMEOUT_TOO_HIGH at 1

// Positive test: empty balanced brackets match tags.compact() == "[]".
test "flags empty bracket tag list" on Config """
  tags = []
""" expect EMPTY_TAGS at 1

// Negative test: retry block has explicit settings, so compact() != "{}".
test "allows non-empty retry block" on Config """
  retry (max: 3) { backoff = 100 }
""" expect none`;

  return {
    definition,
    files: [
      {
        path: "config/payments.conf",
        text: `# Service gateway settings
tags = []
timeout = payments 2500
timeout = fraud_api 15000
note "check limit with SRE"
retry (max: 3) {}
`,
      },
    ],
  };
}
