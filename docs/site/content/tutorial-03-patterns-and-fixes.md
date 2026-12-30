# Part 3: Patterns, Captures & Auto-Fixes

Now that ShipGuard sees clean tokens, let's describe *shapes* — reusable patterns, lookarounds, nested balanced
matches, pinpoint `report` spans, and **safe automatic fixes** that respect existing indentation.

::: playground Open Part 3 in the Playground
Load **[ShipGuard · Part 3 ↗](playground/?example=shipguard_part_3)** to inspect shared `pattern` rules,
lookarounds, nested `match`, `report` spans, and auto-fixes live on *OrderFlow*.
:::

## Pattern combinators at a glance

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

## Share `pattern` declarations across `import`s

A `pattern` can be declared inside a `source` (source-local) **or at the top level** so multiple sources across
imported files reuse the exact same grammar building block. Patterns are cycle-safe and even support recursion:

```rspot
pattern http_verb = "MapGet" | "MapPost" | "MapPut" | "MapDelete"
pattern dotted_ref = ident ("." ident)*

source Api from "**/*.cs" {
  preset csharp

  info LEGACY_MAP
    forbid "app" "." verb:http_verb
    where verb == "MapGet"
    report verb
    message "Inspect GET route registration '{verb}'."
}

test "Matches shared http_verb pattern." on Api """
  app.MapGet("/orders", GetOrders);
""" expect LEGACY_MAP at 1
```

## Precision targeting: `report` and nested `match`

Two features turn noisy highlights into surgical diagnostics:

1. **`report <capture>`** keeps surrounding tokens as matching context while underlining **only** the named
   capture (cannot be combined with nested `match`; placed after `where` / `excluding`, before `message`).
2. **Nested `match`** descends into a trailing balanced `parens`, `braces`, or `brackets` group so a flat wildcard
   cannot jump into the next statement or attribute.

```rspot
source Attrs from "**/*.cs" {
  preset csharp

  info EMPTY_JUSTIFICATION
    forbid "SuppressMessage" parens match ("Justification" "=" reason:str)
    where reason.unquote().trim() == ""
    message "SuppressMessage has an empty justification ({reason})."
}

test "Highlights only the inner argument." on Attrs """
  [SuppressMessage("Rule", "ID", Justification = "   ")]
  class Orders {}
""" expect EMPTY_JUSTIFICATION at 1
```

```rspot
source Guard from "**/*.cs" {
  preset csharp

  warn UNSAFE_HTTP_CALL
    forbid not preceded by "safe" call:"http" "." ident
    report call
    message "Wrap '{call}' call with safety guard."
}

test "Skips call preceded by safe marker." on Guard """
  safe http.Get();
""" expect none

test "Flags unguarded call." on Guard """
  http.Get();
""" expect UNSAFE_HTTP_CALL at 1
```

::: note Avoid flat `...` across delimiters
In `"(" ... "Justification" ... ")"`, `...` does not balance parentheses — it can leap straight past `)` into the
next attribute. Prefer `parens`, `braces`, `brackets`, or nested `match`.
:::

## Rule severities & all five `fix` forms

Every rule starts with a severity:

- `error` — causes `rspot analyze` to exit `1`
- `warn` — reported, exits `0` (unless an error also occurs)
- `info` — informational finding, exits `0`

`forbid` rules can attach a single safe edit after `message` (and optional `why`), before optional `tags`:

| Form | What it edits |
| --- | --- |
| `fix "<template>"` | Replaces the diagnostic span (`report` if set, else full match) |
| `fix <capture> with "<template>"` | Replaces the named capture span |
| `fix before [<capture>] "<template>"` | Inserts immediately before the target span |
| `fix after [<capture>] "<template>"` | Inserts immediately after the target span |
| `fix delete [<capture>]` | Deletes the target span |

Let's see **every** fix style in action on *OrderFlow*:

```rspot
source FixDemo from "**/*.cs" {
  preset csharp

  warn USE_UTC_NOW
    forbid "DateTime" "." prop:ident
    where prop == "Now"
    report prop
    message "Use DateTime.UtcNow."
    why "Keep timestamps independent of server timezone."
    fix "UtcNow"
    tags "reliability"

  warn DROP_REDUNDANT_SEMICOLON
    forbid ";" extra:";"
    report extra
    message "Remove redundant semicolon."
    fix delete extra

  warn SPACE_BEFORE_RETURN
    forbid ";" nl:newline not followed by newline kw:"return"
    report kw
    message "Add a blank line before 'return'."
    fix after nl "\n"
}

test "Replaces DateTime.Now with UtcNow." on FixDemo """
  var d = DateTime.Now;
""" expect USE_UTC_NOW at 1 fix """
  var d = DateTime.UtcNow;
"""

test "Deletes redundant semicolon." on FixDemo """
  work();;
""" expect DROP_REDUNDANT_SEMICOLON at 1 fix """
  work();
"""

test "Inserts blank line before return." on FixDemo """
  let x = 1;
  return x;
""" expect SPACE_BEFORE_RETURN at 2 fix """
  let x = 1;

  return x;
"""
```

::: compare before="Before (rspot analyze)" after="After (rspot analyze --fix)"
```csharp
var created = DateTime.Now;
work();;
```
---
```csharp
var created = DateTime.UtcNow;
work();
```
:::

## Match existing indentation cleanly

Fix templates are strictly literal (decoding `\n`, `\r`, `\t`, `\\`, `\"` and dedenting `"""..."""`) — rSpot never
guesses indentation behind your back. Instead, three explicit helpers give you exact control:

- **`.indent(prefix)`** — prepends `prefix` to every non-empty line, keeping blank lines empty and preserving
  `\n` / `\r\n` line endings.
- **`line_indent(capture)`** — leading spaces/tabs of the line containing `capture.start`.
- **`next_indent(capture[, "fallback"])`** — leading spaces/tabs of the first non-empty line after `capture.end`,
  returning `"fallback"` (default `""`) if none follows.

```rspot
source IndentFix from "**/*.cs" {
  preset csharp

  warn REPLACE_STUB_EXCEPTION
    forbid stmt:("throw" "new" "NotImplementedException" parens ";")
    message "Replace stub exception with an explicit guard."
    fix stmt with """
      // TODO: implement
      {line_indent(stmt)}throw new InvalidOperationException("Not yet implemented");
    """
}

test "Preserves leading indentation when fixing." on IndentFix """
  void Handle() {
      throw new NotImplementedException();
  }
""" expect REPLACE_STUB_EXCEPTION at 2 fix """
  void Handle() {
      // TODO: implement
      throw new InvalidOperationException("Not yet implemented");
  }
"""
```

### How `--fix` runs safely

```sh
rspot analyze policies/rules.rspot . --fix
```

- Runs in a bounded **10-pass loop** per file so cascading fixes converge cleanly.
- Detects oscillation/cycles and **rolls back** the affected file instead of corrupting it.
- Respects `--select`, `--ignore`, `--severity`, inline `spot:ignore`, and `--baseline`.
- Cannot be combined with `--write-baseline`.
- Without `--fix`, JSON emits `fix` objects, SARIF emits `fixes`, and the HTML dashboard displays a read-only
  `fix available` pill next to the rule ID.

::: tip Inspect every match with `rspot parse`
```sh
rspot parse policies/rules.rspot services/orders/OrdersController.cs
```
`parse` prints `forbid` and `fact` match trees with captures, `where` pass/fail outcomes, outer vs `report` spans,
and skipped wildcard counts.
:::

::: playground Try Part 3 concepts live
Explore [`nested_calls`](playground/?example=nested_calls), [`unclosed_files`](playground/?example=unclosed_files),
[`highlight_offender`](playground/?example=highlight_offender),
[`empty_justifications`](playground/?example=empty_justifications), and [`shell_true`](playground/?example=shell_true).
:::

::: checkpoint Ready for Part 4
You can match nested, lookaround-guarded, shared patterns and ship safe, indentation-aware auto-fixes. Next, we
unlock every expression operator, quantifier, `has_comment`, `format()`, and all 16 string helper methods.
:::
