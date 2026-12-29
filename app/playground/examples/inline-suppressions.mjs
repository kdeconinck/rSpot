// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating inline spot:ignore comment suppressions in all supported forms. */

/** Returns a workspace showing trailing, standalone, prefix block, multi-rule, and wildcard ignores. */
export function inlineSuppressionsExampleWorkspace() {
  const definition = `// Feature: Inline suppressions ('spot:ignore')
// Real case: Silence specific approved exceptions right in source comments
// (with an optional reason after '--' or ':') without disabling a rule globally.
// Supported forms:
//   - Trailing comment on the same line
//   - Standalone line/block comment on the immediately preceding line
//   - Prefix block comment on the same line
//   - Multiple rule IDs ('RULE_A, RULE_B') or wildcard ('*')
// Note: NO extra rule syntax is required — rSpot recognizes 'spot:ignore'
// automatically in any comment delimiter declared via 'preset' or 'ignore comments'.

source CSharp from "**/*.cs" {
  // 'preset csharp' defines // and /*..*/ comment markers where 'spot:ignore' works.
  preset csharp

  // Rule 1: can be suppressed by ID 'NO_CONSOLE_OUTPUT' or wildcard '*'.
  warn NO_CONSOLE_OUTPUT
    forbid "Console" "." "WriteLine" parens
    message "Avoid Console.WriteLine in application code."
    why "Use structured logging instead."

  // Rule 2: can be suppressed individually or alongside Rule 1 via comma list.
  warn NO_LOCAL_CLOCK
    forbid "DateTime" "." "Now"
    message "Use DateTime.UtcNow instead of DateTime.Now."
    why "Local time causes timezone bugs."
}

// Form 1: trailing comment on the same line suppresses only that line.
test "suppresses finding with trailing spot:ignore" on CSharp """
  Console.WriteLine("banner"); // spot:ignore NO_CONSOLE_OUTPUT -- startup log
""" expect none

// Form 2: standalone comment immediately above suppresses the next line.
test "suppresses finding with standalone comment above line" on CSharp """
  // spot:ignore NO_LOCAL_CLOCK -- local report clock
  var stamp = DateTime.Now;
""" expect none

// Form 3: comma-separated list suppresses multiple rules on the next line.
test "suppresses multiple rules with comma list" on CSharp """
  // spot:ignore NO_CONSOLE_OUTPUT, NO_LOCAL_CLOCK -- legacy bootstrap
  Console.WriteLine(DateTime.Now);
""" expect none

// Negative case: without a matching 'spot:ignore' comment, findings are still reported.
test "still flags unsuppressed occurrence" on CSharp """
  Console.WriteLine("forgotten debug log");
""" expect NO_CONSOLE_OUTPUT at 1`;

  return {
    definition,
    files: [
      {
        path: "src/Startup.cs",
        text: `public class Startup {
  public void Run() {
    // 1) Trailing comment suppresses this line:
    Console.WriteLine("Starting service..."); // spot:ignore NO_CONSOLE_OUTPUT -- banner

    // 2) Standalone comment suppresses the NEXT line:
    // spot:ignore NO_LOCAL_CLOCK -- human-readable splash clock
    var splash = DateTime.Now;

    // 3) Prefix block comment suppresses on the same line:
    /* spot:ignore NO_CONSOLE_OUTPUT: intentional CLI output */ Console.WriteLine("Ready");

    // 4) Wildcard '*' suppresses all rules on the next line:
    // spot:ignore * -- legacy diagnostic dump
    Console.WriteLine(DateTime.Now);

    // 5) Unsuppressed line -> still reported!
    Console.WriteLine("forgotten debug print");
  }
}
`,
      },
    ],
  };
}
