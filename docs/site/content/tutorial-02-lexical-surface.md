# Part 2: Lexical Surface, Presets & Tokens

Right now `NO_TODO` from Part 1 treats comments and string literals as plain text — it matched `TODO` blindly on
line 1 of `OrdersController.cs`. In this chapter you will add `policies/lexical.rspot` to configure comment
exceptions (`doc_comment`), string interpolation holes, built-in token classes (`ident`, `int`), bundled presets,
and a custom character-level `token` for hardcoded hexadecimal keys.

::: playground Compare against the Part 2 checkpoint
Keep editing your workspace from Part 1, or load **[ShipGuard · Part 2 ↗](playground/?example=shipguard_part_2)**
to jump straight to this chapter's completed files.
:::

## Step 1: Create `policies/lexical.rspot` for C#

Look at lines 1–8 of `services/orders/OrdersController.cs` before adding any rule:

```csharp
/// TODO: document pagination contract                                // line 1 (doc comment)
public sealed class OrdersController {
  public void Run() {
    // DateTime.Now inside a comment is ignored.                      // line 4 (ordinary comment)
    var ts = DateTime.Now;                                            // line 5 (real violation)
    // spot:ignore NO_LOCAL_NOW -- legacy snapshot, ticket #482       // line 6 (inline waiver)
    var legacy = DateTime.Now;                                        // line 7 (suppressed!)
    var msg = $"Updated at {DateTime.Now}";                           // line 8 (interpolated code!)
```

We want ShipGuard to:

- **Ignore** line 4 (ordinary comment) and **keep** line 1 visible as a `doc_comment`.
- **Flag** line 5 (`DateTime.Now`) and line 8 (`DateTime.Now` inside an interpolated `$"...{...}"` hole).
- **Suppress** line 7 automatically because of line 6's `spot:ignore NO_LOCAL_NOW` comment.
- **Ignore** plain strings like `"DateTime.Now"` and verbatim strings like `@"DateTime.Now"`.

1. Click **`+`** next to **RULE DEFINITIONS** and create `policies/lexical.rspot`.
2. Add the `OrdersCSharp` source:

```rspot title="policies/lexical.rspot"
// policies/lexical.rspot — Part 2: Presets, doc_comment, interpolations, tokens.

source OrdersCSharp from ProductionCode excluding "**/Generated/**" {
  ignore comments "//", "/*".."*/" except "///", "/**".."*/"
  ignore strings "\"", "@\"".."\"" except "$\"".."{"

  warn NO_LOCAL_NOW
    forbid "DateTime" "." prop:ident
    where prop == "Now"
    report prop
    message "Use DateTime.UtcNow instead of '{prop}'."
    why "Keep stored timestamps independent of server timezone."
    fix "UtcNow"
    tags "reliability", "ci"

  warn DOC_HAS_TODO
    forbid doc:doc_comment
    where doc.includes("TODO")
    message "Remove TODO from documentation comment."
    tags "docs"
}
```

**What this step is doing:**

- `ignore comments "//", "/*".."*/" except "///", "/**".."*/"` skips ordinary comments (even between adjacent
  tokens like `foo /* note */ ()`), while exposing XML/JSDoc comments as whole `doc_comment` tokens so
  `DOC_HAS_TODO` can inspect line 1.
- `ignore strings "\"", "@\"".."\"" except "$\"".."{"` skips normal `"..."` and verbatim `@"..."` strings, but
  pauses skipping inside `$"...{...}"` interpolation holes so line 8 is still analyzed.
- `NO_LOCAL_NOW` uses `report prop` to underline only `Now` (not all of `DateTime.Now`) and attaches `fix "UtcNow"`
  (which we'll run in Part 3).

| String form | Escaping rule | Example |
| --- | --- | --- |
| Single delimiter (except backtick) | Backslash escapes (`\"`) only | `ignore strings "\""` |
| Paired delimiter | Doubled closing quote (`""`) only | `ignore strings "@\"".."\""` |
| Backtick delimiter | No escape handling | `` ignore strings "`" `` |
| `except "<prefix>".."<open>"` | Backslash escapes; pauses inside `{...}` | `except "$\"".."{"` |

::: tip Shortcut with `preset` directives
In later chapters you will write `preset csharp` instead of spelling out those two `ignore` lines. Bundled presets
expand transparently into ordinary declarations (`rspot plan` and `rspot tokenize` show their exact effects):

| Preset | What it brings in |
| --- | --- |
| `csharp` | `//`, `/*..*/`; `'...'`, `"..."`, `@"..."`; holes `$"...{"`, `$@"...{"`, `@$"...{"` |
| `json` | Reusable `pattern json_member = str ":"` with JSON strings kept visible |
| `python` | `#` comments; single, double, and triple-quoted strings (f-strings skipped in full) |

Unknown or repeated presets fail at compile time. C# raw string literals and Python raw-string escape semantics are
not modeled by the bundled presets.
:::

## Step 2: Add numeric & custom-token sources

Now check two more files in *OrderFlow*:

- `services/orders/routes.flow` line 4 has `timeout = 000` (leading zeros representing numeric zero).
- `ops/deploy.py` line 2 has `api_key = 0xdeadbeef12` (a long hardcoded hex key), while line 3 has `mask = 0x0f`
  (a harmless short bitmask).

Append `ConfigCheck` and `Secrets` to `policies/lexical.rspot`:

```rspot title="policies/lexical.rspot"
source ConfigCheck from "**/*.flow" {
  ignore comments "#"

  warn ZERO_TIMEOUT
    forbid "timeout" "=" n:int
    where n < 1
    message "Timeout must be positive, got '{n}'."
    tags "reliability"
}

source Secrets from "**/*.py" {
  preset python
  token hex_key = '0' 'x' ('0'..'9' | 'a'..'f' | 'A'..'F')+

  error HARDCODED_HEX_KEY
    forbid k:hex_key
    where k.length() >= 10
    message "Hardcoded hexadecimal key '{k}'."
    why "Load credentials from a secret manager instead."
    tags "security", "ci"
}
```

**What this step is doing:**

- **`ConfigCheck`** matches `n:int`. Even though `000` is three characters wide, rSpot compares `int` captures
  **numerically** for `<`, `<=`, `>`, `>=` (so `000 < 1` is `true` while its raw text `'000'` stays intact in the
  message!).
- **`Secrets`** loads `preset python` to ignore `#` comments and Python strings, then defines a custom character
  pattern `token hex_key` matching `0x` followed by one or more hex digits. `where k.length() >= 10` catches
  `0xdeadbeef12` (12 chars) while ignoring `0x0f` (4 chars).

Custom `token` expressions support single chars (`'a'`), ranges (`'0'..'9'`, `'a'..'f'`), negation (`~'\n'`),
alternation (`|`), grouping (`(...)`), and quantifiers (`?`, `*`, `+`).

::: warning Overlapping custom tokens fail at compile time
Two custom tokens with overlapping starting characters — or a custom token that swallows a registered symbol literal
such as `:` or `.` — are rejected at compile time so rules cannot silently hide one another's matches.
:::

Here are all **eight built-in token classes** you will use across ShipGuard:

| Token | Matches | Typical ShipGuard use |
| --- | --- | --- |
| `ident` | Letters, digits, `_` | Route verbs, method names, variable names |
| `int` | Unsigned integer literals | Timeouts, retries, pool weights |
| `str` | Quoted string literals | Route paths, JSON keys, config values |
| `doc_comment` | Comment matching `ignore comments ... except ...` | XML doc comments (`///`) and JSDoc (`/** */`) |
| `newline` | Line break (`\r\n` or `\n`) | Blank-line checks, formatting rules |
| `parens` | Balanced `(...)` group | Argument lists, method signatures |
| `braces` | Balanced `{...}` group | Method bodies, JSON objects, Rego blocks |
| `brackets` | Balanced `[...]` group | C# attributes, arrays, slices |

::: note Inline literal matching guarantees
- **Longest match wins:** `"=="` beats `"="`, so `"a" "=" "b"` never misfires inside `a == b`.
- **Automatic word boundaries:** `"if"` or `"route"` never match inside `iffy` or `router`.
- **Demand-driven registration:** A token class is only lexed when referenced in that `source`; whenever a rule uses
  `str`, plain `"..."` strings stay emitted as `str` tokens even if `ignore strings` is configured.
:::

## Step 3: Import `policies/lexical.rspot` in `rules.rspot`

Open `rules.rspot` and add the import for `policies/lexical.rspot` (keeping `policies/foundation.rspot` too if you
want all rules cumulative — the standalone Part 2 checkpoint loads `shared.rspot` + `lexical.rspot`):

```rspot title="rules.rspot"
// ShipGuard · Part 2: Lexical surface, presets & tokens
import "policies/shared.rspot"
import "policies/lexical.rspot"
```

## Step 4: Verify findings and inspect `Tokens`

Check the **Findings** tab (and toggle **Suppressed** on!), or run:

```sh
rspot analyze rules.rspot . --no-cache --show-suppressed
```

You should see **5 active findings** (`1` error, `4` warnings) and **1 suppressed finding**:

| Rule | Location | Message |
| --- | --- | --- |
| `HARDCODED_HEX_KEY` | `ops/deploy.py@2:11` | Hardcoded hexadecimal key '0xdeadbeef12'. |
| `DOC_HAS_TODO` | `services/orders/OrdersController.cs@1:1` | Remove TODO from documentation comment. |
| `NO_LOCAL_NOW` | `services/orders/OrdersController.cs@5:23` | Use DateTime.UtcNow instead of 'Now'. |
| `NO_LOCAL_NOW` | `services/orders/OrdersController.cs@8:38` | Use DateTime.UtcNow instead of 'Now'. |
| `ZERO_TIMEOUT` | `services/orders/routes.flow@4:1` | Timeout must be positive, got '000'. |

And in **Suppressed findings**: `NO_LOCAL_NOW` at `services/orders/OrdersController.cs@7:27`
(`legacy snapshot, ticket #482`).

Now inspect how rSpot actually tokenized `OrdersController.cs`:

1. In the Playground, set **Target** to `services/orders/OrdersController.cs`, open the **Tokens** tab, and check
   **Ignored**.
2. Locally, run:

```sh
rspot tokenize --show-ignored rules.rspot services/orders/OrdersController.cs
```

Confirm that:

- Line 1 (`/// TODO: ...`) appears as a visible **`doc_comment`**.
- Line 4 (`// DateTime.Now ...`) and line 6 (`// spot:ignore ...`) appear as **ignored `comment`** spans.
- Line 8 (`$"Updated at {DateTime.Now}"`) skips the string prefix and emits `DateTime`, `.`, `Now` inside `{...}`.

Whenever a pattern unexpectedly misses in your own rules, `tokenize --show-ignored` shows the first unexpected
non-whitespace gap immediately.

::: playground Explore standalone Part 2 examples
Try [`presets`](playground/?example=presets), [`ignore_strings`](playground/?example=ignore_strings),
[`timeout_limits`](playground/?example=timeout_limits), and [`hex_secrets`](playground/?example=hex_secrets).
:::

::: checkpoint Part 2 complete — ready for Part 3
ShipGuard now separates real code from comments, strings, and interpolations, and catches `HARDCODED_HEX_KEY`,
`DOC_HAS_TODO`, `NO_LOCAL_NOW` (twice, plus one suppressed), and `ZERO_TIMEOUT`. Next, you add shared patterns,
lookarounds, nested balanced `match`, and indentation-aware auto-fixes.
:::
