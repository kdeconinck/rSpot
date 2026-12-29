// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating top-level files named file sets. */

/** Returns a workspace sharing a named file set across sources with extra per-source exclusions. */
export function fileSetsExampleWorkspace() {
  const definition = `// Feature: Named file sets ('files')
// Real case: Share one production glob definition across multiple sources and
// layer extra 'excluding' globs onto individual sources without repeating lists.
// Open the Plan tab to see the file set and each source's resolved globs.

files ProductionCode = "**/*.cs" excluding "**/*Tests/**", "**/*.Tests.*/**", "**/obj/**", "**/bin/**"

source Code from ProductionCode {
  preset csharp
  warn NO_THREAD_SLEEP
    forbid "Thread" "." "Sleep"
    message "Avoid blocking threads in production code."
    why "Blocking calls starve the thread pool under load."
}

source Api from ProductionCode excluding "**/Generated/**" {
  preset csharp
  warn NO_CONSOLE_WRITE
    forbid "Console" "." "WriteLine"
    message "Use structured logging instead of Console.WriteLine."
    why "Raw stdout calls bypass log levels and correlation IDs."
}

test "skips test projects inherited from ProductionCode" {
  file "OrdersTests/OrdersTests.cs" = """
    Thread.Sleep(10);
    Console.WriteLine("test");
  """;
  expect none
}

test "skips generated files excluded by Api only" {
  file "src/Generated/OrdersDto.cs" = """
    Console.WriteLine("generated");
  """;
  expect none
}

test "flags production code matching ProductionCode" {
  file "src/OrdersController.cs" = """
    Console.WriteLine("ok");
  """;
  expect NO_CONSOLE_WRITE at 1
}`;

  return {
    definition,
    files: [
      {
        path: "src/OrdersController.cs",
        text: `public sealed class OrdersController {
  public void Run() {
    Thread.Sleep(10);
    Console.WriteLine("ok");
  }
}
`,
      },
      {
        path: "src/Generated/OrdersDto.cs",
        text: `// Excluded by Api's extra excluding clause.
public sealed class OrdersDto {
  public void Dump() {
    Console.WriteLine("generated");
  }
}
`,
      },
      {
        path: "OrdersTests/OrdersTests.cs",
        text: `// Excluded by ProductionCode for both sources.
public sealed class OrdersTests {
  public void Run() {
    Thread.Sleep(10);
    Console.WriteLine("test");
  }
}
`,
      },
    ],
  };
}
