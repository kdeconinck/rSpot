# Policies for application code

Use a small lexical preset to focus on executable text, then inspect the precise constructs your convention needs.
This guide builds a C# timestamp policy and explains how to grow into route-level checks.

::: playground Try this C# policy live in the Playground
Open **[Policies for C# ↗](playground/?example=scenario_csharp)** with `Clock.cs`, `Tests/ClockTests.cs`, and all 4
inline tests preloaded — or explore **[Duplicate C# routes ↗](playground/?example=csharp_duplicate_routes)** and
**[C# Web API + OPA Rego ↗](playground/?example=csharp_opa_routes)**.
:::

## Choose a convention with a clear boundary

The rule will flag `DateTime.Now` in production code. It will allow comments, ordinary strings, and test helpers.
Download [the complete tested policy](downloads/csharp/rules.rspot):

{{example:csharp/rules.rspot}}

The `csharp` preset expands to ordinary lexical declarations for comments and supported string forms. It skips
regular and verbatim strings, but exposes code inside supported interpolated expression holes. The fourth test
uses a virtual path to exercise the per-rule exclusion; single-source tests do not provide that chosen file path.

## Inspect before adding conditions

Create a small `Clock.cs` containing an actual call, a commented call, and a string mentioning it:

```csharp
var created = DateTime.Now;
// DateTime.Now is mentioned in a comment.
var description = "DateTime.Now";
var label = $"Created at {DateTime.Now}";
```

```sh
rspot tokenize rules.rspot Clock.cs
rspot parse rules.rspot Clock.cs
rspot test rules.rspot
rspot analyze rules.rspot src --show-snippets
```

Parse should show two matches: the direct reference and the interpolation expression. The comment and ordinary
string should not appear as violations. If a preset skips a construct you wanted to inspect, adapt its declarations
explicitly and use token output to verify the result.

This policy recognizes a textual member access. It does not resolve whether a local symbol named `DateTime` is the
framework type, nor does it follow aliases or infer types. Design rules around conventions with acceptable lexical
boundaries and test the ambiguities that matter in your project.

## Model chained API declarations

For richer conventions, extract a record once and attach several checks. This pattern models a deliberately narrow
route registration form with simple handler names and optional string arguments in chained calls:

```rspot
source Api from "**/*.cs" {
  preset csharp
  pattern verb = "MapGet" | "MapPost" | "MapPut" | "MapDelete"

  fact Route match method:verb "(" path:str "," ident ")" chain:("." ident "(" str? ")")* {
    has_tag = chain contains ".WithTags("
    has_auth = chain contains ".RequireAuthorization(" || chain contains ".AllowAnonymous("
  }

  warn MISSING_TAG
    for each r in Route
    where !r.has_tag
    message "Route {r.path.unquote()} needs a documentation tag."

  warn MISSING_AUTH
    for each r in Route
    where !r.has_auth
    message "Route {r.path.unquote()} must declare its authentication policy."

  error DUPLICATE_ROUTE
    unique Route by (method, path)
    message "Duplicate {method} route {path.unquote()}."
}
```

Use **Facts**, not Parse tree, to inspect these route declarations. Confirm `has_tag` and `has_auth` independently.
Test a route missing only a tag, another missing only authentication, and a clean route. Then use a multi-file test
for a duplicate registration.

The pattern is intentionally explicit: lambdas, multiple tag arguments, and arbitrary expressions need their own
patterns and tests. Prefer adding one observed call shape over introducing a broad wildcard that absorbs the next
statement. The repository's
[application suite](https://github.com/kdeconinck/rSpot/tree/main/examples/app-code-suite) includes a larger example.

## Know the preset boundaries

The bundled presets are lexical conventions, not full parsers. C# raw strings are not modeled. Python formatted
strings are skipped in full, and Python raw-string escape semantics are not modeled. JSON strings remain available
for key/value matching. See [presets in the language reference](language.md#lexical-presets).

When your language uses a string form that the preset does not handle, add fixtures containing that form before
relying on a check. The [debugger lab](debugger.md) gives a repeatable process for deciding which stage needs work.
