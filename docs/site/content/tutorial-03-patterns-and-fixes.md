# Part 3: Patterns, Captures & Auto-Fixes

With clean tokens in place, ShipGuard can now match *code shapes* — reusable patterns, lookbehinds, nested balanced
matches, pinpoint `report` spans, and **safe automatic fixes**. In this chapter you will add `pattern http_verb` to
`policies/shared.rspot` and build `policies/patterns.rspot` to inspect five distinct constructs in
`services/orders/OrdersController.cs`.

::: playground Compare against the Part 3 checkpoint
Keep building from Part 2, or open **[ShipGuard · Part 3 ↗](playground/?example=shipguard_part_3)** to compare
your workspace with the finished checkpoint.
:::

## Step 1: Add a shared `pattern` to `policies/shared.rspot`

Open `policies/shared.rspot` and append a top-level `pattern` declaration for ASP.NET endpoint mapping verbs:

```rspot title="policies/shared.rspot"
// policies/shared.rspot — Reusable file sets, define helpers, and shared patterns.

files ProductionCode = "**/*.cs"
  excluding "**/*Tests/**", "**/*.Tests.*/**", "**/obj/**", "**/bin/**"

define component_key(dir) = dir.last("/").lower().replace(".", "_")
define is_prod_env(env) = env in ("prod", "production")

pattern http_verb = "MapGet" | "MapPost" | "MapPut" | "MapDelete"
```

**What this step is doing:** Placing `pattern http_verb` at the top level lets any `source` in any imported file
reuse it (source-local patterns also work). Patterns are cycle-safe and even support recursion.

Quick reference of all pattern combinators you will use:

| Combinator | Syntax | Meaning |
| --- | --- | --- |
| Sequence | `"app" "." ident` | Tokens in order (whitespace ignored) |
| Alternation | `"MapGet" \| "MapPost"` | First matching branch |
| Grouping | `("A" \| "B")` | Groups items for alternation or quantifiers |
| Optional | `str?` | Zero or one |
| Zero or more | `("." ident parens)*` | Backtracking repetition |
| One or more | `ident+` | One or more repetitions |
| Flat skip | `"(" ... ")"` | Skips tokens flatly to next anchor (not balanced!) |
| Lookahead | `[not] followed by "if"` | Zero-width forward assertion (no captures inside) |
| Lookbehind | `[not] preceded by "unsafe"` | Zero-width backward assertion (no captures inside) |
| Capture | `verb:ident`, `body:braces` | Saves span for `where`, `message`, `why`, `fix`, `fact` |

::: warning Guaranteed captures across branches
If a named capture appears in only *some* branches of an alternation — for example `(a:ident | "none")` — rSpot
raises a compile-time error so `where`, templates, and `fix` can never read an unbound value.
:::

## Step 2: Create `policies/patterns.rspot`

Look at the target lines in `services/orders/OrdersController.cs`:

- Line 9: `safe http.Get();` (already guarded — must **not** fire)
- Line 10: `http.Get();` (unguarded — must fire `UNSAFE_HTTP_CALL`)
- Line 11: `work();;` (redundant semicolon — auto-delete the second `;`)
- Line 20: `      throw new NotImplementedException();` (stub — replace while keeping indentation!)
- Line 24: `  app.MapGet("/orders", GetOrders);` (matches shared `http_verb`)
- Line 26: `[SuppressMessage("Design", "CA1001", Justification = "   ")]` (empty justification inside `(...)`)

1. Click **`+`** next to **RULE DEFINITIONS** and create `policies/patterns.rspot`.
2. Paste the following `PatternChecks` source:

```rspot title="policies/patterns.rspot"
// policies/patterns.rspot — Part 3: Shared patterns, lookarounds, report, fixes.

source PatternChecks from ProductionCode excluding "**/Generated/**" {
  preset csharp

  info LEGACY_MAP
    forbid "app" "." verb:http_verb
    where verb == "MapGet"
    report verb
    message "Inspect GET route registration '{verb}'."
    tags "api"

  info EMPTY_JUSTIFICATION
    forbid "SuppressMessage" parens match ("Justification" "=" reason:str)
    where reason.unquote().trim() == ""
    message "SuppressMessage has an empty justification ({reason})."
    tags "hygiene"

  warn UNSAFE_HTTP_CALL
    forbid not preceded by "safe" call:"http" "." ident
    report call
    message "Wrap '{call}' call with safety guard."
    tags "security"

  warn DROP_REDUNDANT_SEMICOLON
    forbid ";" extra:";"
    report extra
    message "Remove redundant semicolon."
    fix delete extra
    tags "style"

  warn REPLACE_STUB_EXCEPTION
    forbid stmt:("throw" "new" "NotImplementedException" parens ";")
    message "Replace stub exception with an explicit guard."
    fix stmt with """
      // TODO: implement
      {line_indent(stmt)}throw new InvalidOperationException("Not yet implemented");
    """
    tags "hygiene"
}
```

**What this step is doing:**

- **`LEGACY_MAP`** references the shared `http_verb` pattern and uses `report verb` to underline only `MapGet` on
  line 24 while keeping `"app" "."` as required context.
- **`EMPTY_JUSTIFICATION`** uses **nested `match`** inside a balanced `parens` group. Unlike flat `"(" ... ")"`
  (which can leap past `)` into the next attribute), `parens match (...)` stops strictly at the matching `)`.
  Note: `report` cannot be combined with nested `match`.
- **`UNSAFE_HTTP_CALL`** uses a negative lookbehind (`not preceded by "safe"`) so line 9 is skipped and only
  line 10 fires — underlining just `http` thanks to `report call`.
- **`DROP_REDUNDANT_SEMICOLON`** uses `fix delete extra` to delete only the second `;` on line 11.
- **`REPLACE_STUB_EXCEPTION`** uses `fix stmt with """..."""` together with **`{line_indent(stmt)}`** so the
  replacement second line keeps the exact 6-space indentation of line 20!

### Rule severities & all five `fix` forms

Every rule starts with a severity (`error` exits `1`; `warn` and `info` exit `0`). `forbid` rules accept a single
fix right after `message` (and optional `why`), before optional `tags`:

| Form | What it edits |
| --- | --- |
| `fix "<template>"` | Replaces the diagnostic span (`report` if set, else full match) |
| `fix <capture> with "<template>"` | Replaces the named capture span |
| `fix before [<capture>] "<template>"` | Inserts immediately before the target span |
| `fix after [<capture>] "<template>"` | Inserts immediately after the target span |
| `fix delete [<capture>]` | Deletes the target span |

Fix templates are strictly literal (decoding `\n`, `\r`, `\t`, `\\`, `\"` and dedenting `"""..."""`). Three
explicit helpers control indentation:

- **`.indent(prefix)`** — prepends `prefix` to every non-empty line, preserving blank lines and line endings.
- **`line_indent(capture)`** — leading spaces/tabs of the line containing `capture.start`.
- **`next_indent(capture[, "fallback"])`** — leading spaces/tabs of the first non-empty line after `capture.end`.

::: tip Want worked examples of `fix before`, `fix after`, `.indent()`, and `next_indent()`?
After finishing Part 8, follow the three-part ordering capstone:
[Part 9](tutorial-09-ordering-detection.md) → [Part 10](tutorial-10-ordering-fixes.md) →
[Part 11](tutorial-11-grouping-and-indent.md).
:::

## Step 3: Import `policies/patterns.rspot` in `rules.rspot`

```rspot title="rules.rspot"
// ShipGuard · Part 3: Patterns, captures & auto-fixes
import "policies/shared.rspot"
import "policies/patterns.rspot"
```

## Step 4: Verify findings and inspect `Parse tree`

Check the **Findings** tab (or run `rspot analyze rules.rspot . --no-cache`). You should see **5 findings**
(`3` warnings, `2` info) — all in `services/orders/OrdersController.cs`:

| Rule | Location | Message |
| --- | --- | --- |
| `UNSAFE_HTTP_CALL` | `OrdersController.cs@10:5` | Wrap 'http' call with safety guard. |
| `DROP_REDUNDANT_SEMICOLON` | `OrdersController.cs@11:12` | Remove redundant semicolon. |
| `REPLACE_STUB_EXCEPTION` | `OrdersController.cs@20:7` | Replace stub exception with an explicit guard. |
| `LEGACY_MAP` | `OrdersController.cs@24:7` | Inspect GET route registration 'MapGet'. |
| `EMPTY_JUSTIFICATION` | `OrdersController.cs@26:38` | SuppressMessage has an empty justification ("   "). |

Confirm line 9 (`safe http.Get();`) is **not** reported!

Now inspect *why* each rule matched:

1. In the Playground, set **Target** to `services/orders/OrdersController.cs` and open the **Parse tree** tab.
2. Locally, run:

```sh
rspot parse rules.rspot services/orders/OrdersController.cs
```

You will see every `forbid` match tree, captured spans, `where` pass/fail outcomes, and outer vs `report` spans.

## Step 5: Preview and apply safe auto-fixes locally

With the CLI (after exporting the ZIP or in your local folder), apply the fixes in `policies/patterns.rspot`:

```sh
rspot analyze rules.rspot . --fix
```

::: compare before="Before (OrdersController.cs)" after="After (rspot analyze --fix)"
```csharp
    work();;
    void Stub() {
      throw new NotImplementedException();
    }
```
---
```csharp
    work();
    void Stub() {
      // TODO: implement
      throw new InvalidOperationException("Not yet implemented");
    }
```
:::

How `--fix` stays safe:

- Runs in a bounded **10-pass loop** per file so cascading fixes converge cleanly.
- Detects oscillation/cycles and **rolls back** the affected file instead of corrupting it.
- Respects `--select`, `--ignore`, `--severity`, inline `spot:ignore`, and `--baseline`.
- Cannot be combined with `--write-baseline`.
- Without `--fix`, JSON emits `fix` objects, SARIF emits `fixes`, and the HTML dashboard shows a read-only
  `fix available` pill next to the rule ID.

::: playground Explore standalone Part 3 examples
Try [`nested_calls`](playground/?example=nested_calls), [`unclosed_files`](playground/?example=unclosed_files),
[`highlight_offender`](playground/?example=highlight_offender),
[`empty_justifications`](playground/?example=empty_justifications), and [`shell_true`](playground/?example=shell_true).
:::

::: checkpoint Part 3 complete — ready for Part 4
You added shared `pattern http_verb` and built `policies/patterns.rspot`, catching **5 findings** with surgical
`report` spans, nested `match`, lookbehind guards, and indentation-preserving auto-fixes. Next, you unlock
operators, `count()`, balanced-list quantifiers, `has_comment()`, and all 16 string helpers.
:::
