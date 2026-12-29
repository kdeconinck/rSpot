// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Real-world C# backend guardrails showcasing presets, balanced-group operators, tags, and spot:ignore. */

const csharpRules = `// Real-world C# backend guardrails.
// Showcases: preset csharp, excluding, reusable patterns, report,
// nested match, brackets, int, all/any/none, item/item_count,
// count(target, pattern), tags, string helpers, and spot:ignore.

source CSharp from "**/*.cs" excluding "**/obj/**", "**/bin/**", "**/Generated/**" {
  // Expand the built-in C# lexical preset:
  // ignores // and /*..*/ comments, char literals, "..." and @"..."
  // strings, while STILL scanning inside $"...{expr}" interpolations.
  preset csharp

  // Reusable pattern matched anywhere in the source.
  pattern raw_output = ("Console" | "Debug") "." "WriteLine"

  // 1) Forbid raw console/debug calls, using rule tags for filtering.
  warn NO_RAW_OUTPUT
    forbid kind:raw_output parens
    message "Avoid '{kind}' in application code."
    why "Use the structured logger so logs carry correlation IDs."
    tags "observability", "style"

  // 2) 'report' underlines only the captured member ('Now'), not 'DateTime.'.
  // Rule-level 'excluding' skips unit tests after the 'forbid' clause.
  warn NO_DATETIME_NOW
    forbid "DateTime" "." member:"Now"
    excluding "**/Tests/**"
    report member
    message "Use 'DateTime.UtcNow' instead of 'DateTime.{member}'."
    why "Local wall-clock time causes timezone and DST bugs."
    tags "reliability"

  // 3) Nested 'match' on a balanced 'parens' group checks attribute arguments
  // without leaking across lines into neighboring attributes.
  warn SUPPRESS_MISSING_REASON
    forbid "SuppressMessage" args:parens
    where args does not contain ("Justification" "=" str)
    message "SuppressMessage is missing a 'Justification' argument."
    why "Document why a static-analysis warning is suppressed."
    tags "maintainability"

  // Extract only the Justification string inside SuppressMessage(...).
  info SUPPRESS_EMPTY_REASON
    forbid "SuppressMessage" parens match ("Justification" "=" reason:str)
    where reason.unquote().trim().length() == 0
    message "SuppressMessage has an empty justification ({reason})."
    why "Provide a meaningful explanation instead of a blank string."
    tags "maintainability"

  // 4) Built-in 'int' token catches excessive hardcoded HTTP timeouts.
  warn LONG_HTTP_TIMEOUT
    forbid "TimeoutSeconds" "=" seconds:int
    where seconds > 60
    report seconds
    message "Timeout of {seconds}s exceeds the 60s service budget."
    why "Long retries amplify cascading failures during outages."
    tags "reliability"

  // 5) Balanced-group list helpers (item_count, item, any, all, none):
  // inspect top-level comma-separated parameters inside method signatures.
  fact Method
    match mods:("public" | "private" | "internal") is_async:"async"?
          ret:ident name:ident args:parens body:braces {
      arg_count = item_count(args, ",")
      first_arg = item(args, ",", 0)
      last_arg = item(args, ",", -1)
      has_object_arg = any p in args by "," (p.trim().startsWith("object "))
      has_no_raw_sql = none p in args by "," (p.lower().includes("rawsql"))
      all_named = all p in args by "," (p.trim().includes(" "))
      await_count = count(body, "await")
    }

  warn TOO_MANY_PARAMETERS
    for each m in Method
    where m.arg_count > 4
    message "'{m.name}' takes {m.arg_count} parameters (last: '{m.last_arg}')."
    why "Group related parameters into a request record (max 4)."
    tags "maintainability"

  error NO_OBJECT_PARAMETER
    for each m in Method
    where m.has_object_arg
    message "'{m.name}' accepts an untyped 'object' parameter."
    why "Use a strongly typed parameter or generic instead."
    tags "type-safety"

  warn ASYNC_WITHOUT_AWAIT
    for each m in Method
    where m.is_async == "async" && m.ret not in ("void") && m.await_count == 0
    message "Async method '{m.name}' has {m.await_count} 'await' expressions."
    why "Drop 'async' if the method executes synchronously."
    tags "performance"

  // 6) Inspect C# attributes using the built-in 'brackets' token.
  warn EMPTY_ROUTE_ATTRIBUTE
    forbid attr:brackets
    where attr.compact().startsWith("[Http")
      && attr.includes("\\"\\"")
    message "HTTP route attribute {attr} uses an empty template string."
    why "Declare an explicit route template for every endpoint."
    tags "api"
}

test "flags Console.WriteLine outside comments and strings" on CSharp """
  // Console.WriteLine("ignored comment");
  var sample = "Console.WriteLine";
  Console.WriteLine("real call");
""" expect NO_RAW_OUTPUT at 3

test "checks DateTime.Now inside interpolated string holes" on CSharp """
  var stamp = $"generated-{DateTime.Now}";
""" expect NO_DATETIME_NOW at 1

test "ignores DateTime.Now in verbatim strings" on CSharp """
  var example = @"DateTime.Now";
""" expect none

test "respects inline spot:ignore with justification" on CSharp """
  Console.WriteLine("booting"); // spot:ignore NO_RAW_OUTPUT -- startup log
""" expect none

test "flags SuppressMessage missing Justification" on CSharp """
  [SuppressMessage("Performance", "CA1822")]
""" expect SUPPRESS_MISSING_REASON at 1

test "flags async method without await" on CSharp """
  public async Task LoadUser(int id) {
    return;
  }
""" expect ASYNC_WITHOUT_AWAIT at 1

test "flags method with untyped object parameter" on CSharp """
  public void Save(object payload) {
    return;
  }
""" expect NO_OBJECT_PARAMETER at 1

test "excludes DateTime.Now under Tests folders" {
  file "src/Tests/ClockTests.cs" = """
    var now = DateTime.Now;
  """;
  expect none
}`;

const billingService = `// Billing service with intentional findings AND inline suppressions.
using System.Diagnostics.CodeAnalysis;
using System.Threading.Tasks;

namespace Acme.Billing;

public class BillingService {
  // Trailing spot:ignore suppresses the finding on the SAME line.
  public void Boot() {
    Console.WriteLine("Billing starting"); // spot:ignore NO_RAW_OUTPUT -- banner
    var msg = $"Now: {DateTime.Now}";
  }

  // Standalone spot:ignore suppresses the IMMEDIATELY FOLLOWING line.
  // spot:ignore LONG_HTTP_TIMEOUT -- batch exports need 2 minutes
  public int TimeoutSeconds = 120;

  // Prefix block comment suppresses on the same line.
  public void LegacyTimeout() {
    var TimeoutSeconds = /* spot:ignore LONG_HTTP_TIMEOUT */ 90;
  }

  [SuppressMessage("Design", "CA1031", Justification = "   ")]
  public async Task<string> FetchInvoice(int id) {
    // No await inside this async method.
    return id.ToString();
  }

  public void ProcessPayment(
    string tenantId,
    string orderId,
    decimal amount,
    string currency,
    string idempotencyKey
  ) {
    Console.WriteLine(orderId);
  }

  public void AuditPayload(object payload) {
    // Verbatim string is ignored by preset csharp:
    var note = @"DateTime.Now is mentioned in documentation only.";
  }
}
`;

const generatedFile = `// Files under Generated/ are excluded by the source block.
public class AutoGenerated {
  public void Dump() {
    Console.WriteLine("ignored because Generated/ is excluded");
    var t = DateTime.Now;
  }
}
`;

const testFile = `// Files under Tests/ are excluded from NO_DATETIME_NOW only.
public class BillingClockTests {
  public void ChecksLocalClock() {
    var local = DateTime.Now;
  }
}
`;

/** Returns a C# showcase workspace covering presets, list helpers, counts, tags, and suppressions. */
export function csharpExampleWorkspace() {
  return {
    definition: csharpRules,
    files: [
      { path: "src/Billing/BillingService.cs", text: billingService },
      { path: "src/Generated/AutoGenerated.cs", text: generatedFile },
      { path: "src/Tests/BillingClockTests.cs", text: testFile },
    ],
  };
}
