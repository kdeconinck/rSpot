// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Focused example demonstrating scoped contains and count(target, pattern) expressions. */

/** Returns a workspace finding async methods without await and overly dense branching. */
export function asyncWithoutAwaitExampleWorkspace() {
  const definition = `// Feature: Scoped pattern checks ('contains') & counting ('count(target, pattern)')
// Real case: Find C# 'async' methods that never use 'await' (wasted state
// machine overhead), and flag overly branchy methods using a simple 'if' count.
// Both strip outer delimiters and honor ignored comments and strings!

source CSharp from "**/*.cs" {
  // Skip C# comments and string literals so 'await' or 'if' in prose are ignored.
  preset csharp

  // Extracts each 'public async' method's signature and balanced {...} body.
  fact AsyncMethod
    match "public" "async" ret:ident name:ident args:parens body:braces {
      // 'count(body, <pattern>)' counts non-overlapping matches inside 'body' only.
      await_count = count(body, "await")
      if_count = count(body, "if")
      // 'contains' returns a boolean when you only care about presence, not count.
      has_cancel = args contains "CancellationToken"
    }

  // Flags async methods with zero real 'await' tokens inside their body.
  warn ASYNC_WITHOUT_AWAIT
    for each m in AsyncMethod
    where m.await_count == 0
    message "Async method '{m.name}' has {m.await_count} 'await' expressions."
    why "Remove 'async' if the method does not await any asynchronous work."

  // Flags methods with 3 or more 'if' branches as a complexity hint.
  info TOO_MANY_BRANCHES
    for each m in AsyncMethod
    where m.if_count >= 3
    message "'{m.name}' contains {m.if_count} 'if' branches."
    why "Consider splitting complex branching into focused helper methods."

  // Combines both computed checks: only applies when the method actually awaits work.
  warn MISSING_CANCELLATION_TOKEN
    for each m in AsyncMethod
    where m.await_count > 0 && !m.has_cancel
    message "'{m.name}' awaits work without accepting a CancellationToken."
    why "Propagate cancellation so aborted requests stop doing work."
}

// Negative test: method awaits and accepts CancellationToken -> all rules pass.
test "allows async method that awaits with CancellationToken" on CSharp """
  public async Task Load(CancellationToken ct) {
    await Fetch(ct);
  }
""" expect none

// Edge case: 'await' inside comments and strings is ignored, so await_count == 0.
test "ignores await inside comments and strings" on CSharp """
  public async Task Load(CancellationToken ct) {
    // await Fetch(ct);
    var note = "await something";
  }
""" expect ASYNC_WITHOUT_AWAIT at 1

// Positive test: three 'if' tokens inside the balanced body trigger TOO_MANY_BRANCHES.
test "flags method with three or more if statements" on CSharp """
  public async Task Check(CancellationToken ct) {
    if (a) {}
    if (b) {}
    if (c) {}
    await Done(ct);
  }
""" expect TOO_MANY_BRANCHES at 1`;

  return {
    definition,
    files: [
      {
        path: "src/OrderLoader.cs",
        text: `public class OrderLoader {
  // Clean: awaits with a CancellationToken.
  public async Task LoadOrder(int id, CancellationToken ct) {
    await FetchOrder(id, ct);
  }

  // Flagged: no real 'await' (the comment is ignored!).
  public async Task CachedOrder(int id, CancellationToken ct) {
    // await FetchOrder(id, ct);
    return;
  }

  // Flagged: awaits without CancellationToken AND has 3 'if' branches.
  public async Task SyncOrder(int id) {
    if (id <= 0) return;
    if (id > 999) return;
    if (id == 42) return;
    await Publish(id);
  }
}
`,
      },
    ],
  };
}
