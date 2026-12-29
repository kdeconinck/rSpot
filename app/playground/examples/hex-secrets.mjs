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
  ignore comments "#"
  ignore strings "\\"", "'"

  // Custom tokens match character-by-character before patterns run.
  // Supports single chars ('0'), ranges ('a'..'f'), negation (~'\\n'),
  // alternation (|), grouping (...), and quantifiers (?, *, +).
  token hex_literal = '0' 'x' ('0'..'9' | 'a'..'f' | 'A'..'F')+

  error HARDCODED_HEX_SECRET
    forbid secret:hex_literal
    where secret.length() >= 10
    message "Hardcoded hex value '{secret}' ({secret.length()} chars) looks like a secret."
    why "Load signing keys and tokens from environment variables or a vault."
}

test "flags long hardcoded hex token" on Config """
  SIGNING_KEY = 0xdeadbeef1234
""" expect HARDCODED_HEX_SECRET at 1

test "allows short hex bitmasks" on Config """
  MASK = 0xff00
""" expect none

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
