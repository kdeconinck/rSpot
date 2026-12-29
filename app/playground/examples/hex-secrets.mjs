// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating custom token declarations with character ranges and quantifiers. */

/** Returns a workspace detecting hardcoded hex signing keys using a custom token rule. */
export function hexSecretsExampleWorkspace() {
  const definition = `// Feature: Custom token declarations (ranges, alternation, quantifiers)
// Real case: Catch long hardcoded hexadecimal API keys or signing secrets
// committed in source files, while ignoring short bitmasks like 0xff00.

source Config from "**/*.py" {
  // Skip # comments and both "..." and '...' strings so documented examples
  // do not trigger false positives.
  ignore comments "#"
  ignore strings "\\"", "'"

  // Custom tokens match character-by-character during lexing, before patterns run.
  // Here: literal '0', then 'x', then one or more (+) hex digits from three ranges.
  // Also supports negation (~'\\n'), grouping (...), and quantifiers (?, *, +).
  token hex_literal = '0' 'x' ('0'..'9' | 'a'..'f' | 'A'..'F')+

  // 'secret:hex_literal' captures the matched custom token text as 'secret'.
  // 'where secret.length() >= 10' allows short bitmasks like 0x00ff (6 chars)
  // while flagging long literals like 0xdeadbeef1234 (14 chars).
  error HARDCODED_HEX_SECRET
    forbid secret:hex_literal
    where secret.length() >= 10
    message "Hardcoded hex value '{secret}' ({secret.length()} chars) looks like a secret."
    why "Load signing keys and tokens from environment variables or a vault."
}

// Positive test: 14-char hex literal meets length >= 10 -> error on line 1.
test "flags long hardcoded hex token" on Config """
  SIGNING_KEY = 0xdeadbeef1234
""" expect HARDCODED_HEX_SECRET at 1

// Negative test: 6-char bitmask is shorter than the threshold -> allowed.
test "allows short hex bitmasks" on Config """
  MASK = 0xff00
""" expect none

// Negative test: ignored # comments never produce hex_literal tokens.
test "ignores hex values inside comments" on Config """
  # Example: 0xdeadbeef1234
""" expect none`;

  return {
    definition,
    files: [
      {
        path: "src/settings.py",
        text: `# Bitmasks and short constants are fine (under 10 characters).
STATUS_MASK = 0x00ff
CRC_SEED = 0xabcd

# Long hex literal looks like a hardcoded secret and is flagged:
WEBHOOK_SECRET = 0x9f86d081884c7d65
`,
      },
    ],
  };
}
