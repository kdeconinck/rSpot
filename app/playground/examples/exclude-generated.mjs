// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating source-level and rule-level excluding globs. */

/** Returns a workspace skipping generated code globally and test folders for a single rule. */
export function excludeGeneratedExampleWorkspace() {
  const definition = `// Feature: Source-level and rule-level 'excluding' globs
// Real case: Enforce production logging and clock rules across a repo
// while skipping generated code everywhere and allowing DateTime.Now
// inside unit test folders.

// Source-level 'excluding' skips matching paths for ALL rules in this block.
// Files under obj/, bin/, or Generated/ are never even tokenized or matched.
source App from "**/*.cs" excluding "**/obj/**", "**/bin/**", "**/Generated/**" {
  // Use standard C# comment and string skipping rules.
  preset csharp

  // No rule-level 'excluding' here, so this rule runs in EVERY non-generated file
  // (including unit tests under Tests/).
  warn NO_CONSOLE_WRITE
    forbid "Console" "." "WriteLine" parens
    message "Use the structured logger instead of Console.WriteLine."
    why "Raw stdout calls bypass log levels and correlation IDs."

  // Rule-level 'excluding' comes AFTER 'forbid' and narrows ONLY this rule.
  // DateTime.Now is exempt inside Tests/ while still flagged in production code.
  warn NO_LOCAL_CLOCK
    forbid "DateTime" "." "Now"
    excluding "**/Tests/**"
    message "Use DateTime.UtcNow in production code."
    why "Local time is fine in deterministic unit tests, risky in services."
}

// Multi-file tests supply explicit paths so glob exclusions can be verified.
// 1. Source-level exclusion skips both rules under Generated/.
test "skips generated folders for all rules" {
  file "src/Generated/Client.cs" = """
    Console.WriteLine("generated");
    var t = DateTime.Now;
  """;
  expect none
}

// 2. Rule-level exclusion skips NO_LOCAL_CLOCK inside Tests/.
test "allows DateTime.Now in Tests folders" {
  file "src/Tests/ClockTests.cs" = """
    var t = DateTime.Now;
  """;
  expect none
}

// 3. NO_CONSOLE_WRITE has no rule exclusion, so it still fires inside Tests/.
test "still flags Console.WriteLine in Tests folders" {
  file "src/Tests/ClockTests.cs" = """
    Console.WriteLine("debug");
  """;
  expect NO_CONSOLE_WRITE at 1
}`;

  return {
    definition,
    files: [
      {
        path: "src/Orders/OrderService.cs",
        text: `public class OrderService {
  public void Create() {
    Console.WriteLine("creating order");
    var createdAt = DateTime.Now;
  }
}
`,
      },
      {
        path: "src/Generated/OrderProxy.cs",
        text: `// Entire directory excluded by the source block.
public class OrderProxy {
  public void Log() {
    Console.WriteLine("ignored");
    var t = DateTime.Now;
  }
}
`,
      },
      {
        path: "src/Tests/OrderServiceTests.cs",
        text: `// Excluded from NO_LOCAL_CLOCK only — Console.WriteLine is still flagged!
public class OrderServiceTests {
  public void CreatesOrder() {
    var now = DateTime.Now;
    Console.WriteLine("leftover test output");
  }
}
`,
      },
    ],
  };
}
