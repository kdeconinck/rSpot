# Complete Tutorial — Part 4: Application Code (C#)

In this part you will walk through `examples/app-code-suite`, a realistic C# / ASP.NET-style minimal API rule suite.
It covers all the tricky things real application code throws at you: comments, verbatim strings, interpolated
strings, generated folders, test folders, adjacent attributes, chained calls, and duplicate routes across modules.

## Step 1 — Set Up Exclusions & Interpolated Strings

Open [rules.rspot](../../examples/app-code-suite/rules.rspot):

```rspot
source CSharp from "**/*.cs" excluding "**/obj/**", "**/bin/**", "**/Generated/**" {
  ignore comments "//", "/*".."*/"
  ignore strings "\"", "@\"".."\"" except "$\"".."{"
```

Look closely at the `ignore strings` line:

- `"\"` ignores normal `"..."` strings (handling `\"` escapes).
- `"@\"".."\""` ignores verbatim `@"..."` strings (handling `""` escapes).
- `except "$\"".."{"` keeps skipping text inside `$"..."` interpolated strings, *except* inside the `{...}` code
  holes — so `$"tick:{DateTime.Now}"` is still caught!

Meanwhile, `excluding "**/obj/**", "**/bin/**", "**/Generated/**"` skips build artifacts and generated code for
every rule in the source.

## Step 2 — Style Checks & Per-Rule Exclusions

Reusable `pattern` declarations keep rules readable:

```rspot
  pattern raw_output = ("Console" | "Debug") "." "WriteLine"

  warn NO_RAW_OUTPUT
    forbid kind:raw_output "(" ... ")"
    message "Avoid '{kind}' in application code."
    why "Use structured logging instead of raw console or debug output."

  warn NO_DATETIME_NOW
    forbid "DateTime" "." "Now"
    excluding "**/Tests/**"
    message "Use 'DateTime.UtcNow' instead of 'DateTime.Now'."
    why "Local wall-clock time causes timezone and DST bugs."
```

Notice two handy features:

- `{kind}` prints the exact matched text (`Console.WriteLine` or `Debug.WriteLine`).
- `excluding "**/Tests/**"` goes **after** `forbid` and skips test files for `NO_DATETIME_NOW` only — without
  parsing the repository twice.

## Step 3 — Check Missing and Blank Attribute Reasons

Consider two adjacent attributes in `src/Billing/BillingEndpoints.cs`:

```csharp
[SuppressMessage("Performance", "CA1822")]
[SuppressMessage("Design", "CA1031", Justification = "   ")]
```

We want `SUPPRESS_MISSING_REASON` on line 8 and `SUPPRESS_EMPTY_REASON` on line 9 — never letting the first
attribute's search leak into the second attribute.

A reusable `named_arg` pattern keeps the match strictly inside the `(...)` of one attribute:

```rspot
  pattern named_arg = "," ident "=" str

  warn SUPPRESS_MISSING_REASON
    forbid "SuppressMessage" args:("(" str "," str named_arg* ")")
    where args does not contain ("Justification" "=" str)
    message "SuppressMessage is missing a 'Justification' argument."
    why "Document why a static-analysis warning is suppressed."

  info SUPPRESS_EMPTY_REASON
    forbid "SuppressMessage" "(" str "," str named_arg* "," "Justification" "=" reason:str named_arg* ")"
    where reason.unquote().trim() == ""
    message "SuppressMessage has an empty justification ({reason})."
    why "Provide a meaningful explanation instead of a blank string."
```

> **Why not use `parens` here?**
> In rSpot, using `parens` anywhere inside a `source` wraps *every* `(...)` in that source into a single `parens`
> token. That is great when you do not need to look inside other `(...)` calls with literal `"("` / `")"` — for
> example in `examples/patterns-demo/rules.rspot`. Here, `fact Route` needs to pull `path` out of
> `MapGet("/users", ListUsers)` as a literal `"(" path:str ... ")"`, so keeping `"("` and `")"` consistent across
> the whole `source` makes every rule work cleanly together.

## Step 4 — Required Chained Calls With `fact Route`

Extract every minimal-API registration and compute two yes/no flags right on the fact:

```rspot
  pattern route_verb = "MapGet" | "MapPost" | "MapPut" | "MapDelete"

  fact Route match verb:route_verb "(" path:str "," ident ("." ident)* ")" chain:("." ident "(" str? ")")* {
    has_tags = chain contains ".WithTags("
    has_auth = chain contains ".RequireAuthorization(" || chain contains ".AllowAnonymous("
  }
```

Wait — does multiline fluent chaining work? Yes! Whitespace and newlines are ignored between tokens, so:

```csharp
app.MapGet("/orders", ListOrders)
    .WithTags("Orders");
```

matches just as cleanly as a single line.

You can check the extracted facts with `rspot inspect`:

```sh
cd app
cargo run -- inspect --no-color \
  ../examples/app-code-suite/rules.rspot \
  ../examples/app-code-suite/repo/src/Orders/OrdersEndpoints.cs
```

```text
Route ../examples/app-code-suite/repo/src/Orders/OrdersEndpoints.cs@10:13 [210..271]
├── chain: ".WithTags("Orders")"
├── has_auth: false (computed)
├── has_tags: true (computed)
├── path: ""/orders""
└── verb: "MapGet"

Route ../examples/app-code-suite/repo/src/Orders/OrdersEndpoints.cs@13:13 [286..353]
├── chain: ".RequireAuthorization()"
├── has_auth: true (computed)
├── has_tags: false (computed)
├── path: ""/orders""
└── verb: "MapPost"

Inspected ../examples/app-code-suite/repo/src/Orders/OrdersEndpoints.cs: 2 fact(s).
```

Now attach two short `for each` rules and one cross-module `unique` rule:

```rspot
  warn ROUTE_MISSING_TAGS
    for each r in Route
    where !r.has_tags
    message "Route '{r.verb} {r.path.unquote()}' is missing '.WithTags(...)'."
    why "Every endpoint must belong to an OpenAPI documentation tag."

  warn ROUTE_MISSING_AUTH
    for each r in Route
    where !r.has_auth
    message "Route '{r.verb} {r.path.unquote()}' must declare auth policy."
    why "Call '.RequireAuthorization(...)' or '.AllowAnonymous()' explicitly."

  error DUPLICATE_ROUTE
    unique Route by (verb, path)
    message "Route '{verb} {path.unquote()}' is registered more than once."
    why "Each HTTP verb and path combination must map to a single handler."
```

## Step 5 — Run Tests and Analysis

From `app/`:

```sh
cargo run -- test ../examples/app-code-suite/rules.rspot
cargo run -- analyze --no-color ../examples/app-code-suite/rules.rspot ../examples/app-code-suite/repo
```

All 14 inline tests pass, and `analyze` reports:

```text
[Warn]:  src/Billing/BillingEndpoints.cs@8:6   - SuppressMessage is missing a 'Justification' argument.
[Info]:  src/Billing/BillingEndpoints.cs@9:6   - SuppressMessage has an empty justification ("   ").
[Warn]:  src/Billing/BillingEndpoints.cs@12:21 - Use 'DateTime.UtcNow' instead of 'DateTime.Now'.
[Warn]:  src/Health/HealthEndpoints.cs@8:31    - Use 'DateTime.UtcNow' instead of 'DateTime.Now'.
[Warn]:  src/Orders/OrdersEndpoints.cs@8:9     - Avoid 'Console.WriteLine' in application code.
[Warn]:  src/Orders/OrdersEndpoints.cs@10:13   - Route 'MapGet /orders' must declare auth policy.
[Warn]:  src/Orders/OrdersEndpoints.cs@13:13   - Route 'MapPost /orders' is missing '.WithTags(...)'.
[Error]: src/Users/UsersEndpoints.cs@15:13     - Route 'MapGet /users' is registered more than once.

Analyzed 5 file(s): 1 error(s), 6 warning(s), 1 info - Analysis took 0.004 seconds.
```

Everything behaved exactly as intended:

- `src/Generated/AutoEndpoints.cs` was skipped at the source level.
- `src/Tests/TimeHelperTests.cs` was skipped by `NO_DATETIME_NOW`.
- `Console.WriteLine` in a comment and `DateTime.Now` in plain/verbatim strings were ignored.
- `DateTime.Now` inside `$"tick:{DateTime.Now}"` **was** caught.
- `MapPost /users` stayed clean alongside `MapGet /users` (different verbs).
- The duplicate `MapGet /users` across `Billing` and `Users` was caught and exited with code `1`.

Next: **[Part 5: Testing, Debugging & Running](05-testing-and-running.md)**.
