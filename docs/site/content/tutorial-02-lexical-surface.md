# Part 2: Lexical Surface, Presets & Tokens

Before matching a single rule, ShipGuard needs to know what counts as real code and what counts as noise. In this
chapter you will configure bundled presets, comment exceptions (`doc_comment`), string interpolation holes, all
**eight built-in token classes**, and custom character-level `token` declarations.

::: playground Open Part 2 in the Playground
Load **[ShipGuard · Part 2 ↗](playground/?example=shipguard_part_2)** to run presets, `doc_comment`, interpolation
holes, `int` bounds, and custom hex tokens live — or keep building from
**[Starting point ↗](playground/?example=shipguard_start)**.
:::

## Start fast with lexical `preset` directives

Inside any `source`, a `preset` expands into ordinary, inspectable lexical declarations:

| Preset | What it brings in |
| --- | --- |
| `csharp` | `//`, `/*..*/`; `'...'`, `"..."`, `@"..."`; holes `$"...{"`, `$@"...{"`, `@$"...{"` |
| `json` | Reusable `pattern json_member = str ":"` with JSON strings kept visible |
| `python` | `#` comments; single, double, and triple-quoted strings (f-strings skipped in full) |

You can load one or more distinct presets per source and layer additional rules on top:

```rspot
source OrdersCSharp from "**/*.cs" {
  preset csharp

  warn NO_LOCAL_NOW
    forbid "DateTime" "." "Now"
    message "Use DateTime.UtcNow instead of local clock."
}

test "Ignores comments and plain strings." on OrdersCSharp """
  // DateTime.Now in comment
  var msg = "DateTime.Now";
""" expect none

test "Still inspects interpolated code." on OrdersCSharp """
  var msg = $"At {DateTime.Now}";
""" expect NO_LOCAL_NOW at 1
```

::: note Presets are transparent, not magic
Presets expand before lowering, so `rspot plan` and `rspot tokenize` show their exact effects. Unknown or repeated
preset names fail at compile time with the exact directive span. C# raw string literals and Python raw-string escape
semantics are not modeled by the bundled presets.
:::

## Skip comments and keep `doc_comment` visible

*OrderFlow* requires XML documentation comments on public endpoints while ignoring ordinary implementation comments.
Use `ignore comments ... except ...` together with the built-in `doc_comment` token class:

```rspot
source DocCSharp from "**/*.cs" {
  ignore comments "//", "/*".."*/" except "///", "/**".."*/"

  warn DOC_HAS_TODO
    forbid doc:doc_comment
    where doc.includes("TODO")
    message "Remove TODO from documentation comment."
}

test "Flags TODO inside XML doc comment." on DocCSharp """
  // TODO: ignored ordinary comment
  /// TODO: finish endpoint docs
""" expect DOC_HAS_TODO at 2
```

- Single-string markers (`"//"`, `"#"`) run until the end of the line (or EOF).
- Paired markers (`"/*".."*/"`) run until the closing marker (or EOF).
- `except` carves out documentation markers and exposes each whole matching comment as a `doc_comment` token.
- Ordinary comments are ignored **even between adjacent required tokens** (`foo /* note */ ()` still matches
  `"foo" "(" ")"`). Ignored strings and unknown text between adjacent tokens do **not** act like whitespace.

## Control strings and interpolation holes

Different languages escape strings differently. rSpot models all three conventions directly:

```rspot
ignore strings "\"", "@\"".."\"" except "$\"".."{"
```

| String form | Escaping rule | Example |
| --- | --- | --- |
| Single delimiter (except backtick) | Backslash escapes (`\"`) only | `ignore strings "\""` |
| Paired delimiter | Doubled closing quote (`""`) only | `ignore strings "@\"".."\""` |
| Backtick delimiter | No escape handling | `` ignore strings "`" `` |
| `except "<prefix>".."<open>"` | Backslash escapes; pauses skipping inside `{...}` | `except "$\"".."{"` |

::: tip Why `str` still matches when strings are ignored
Whenever a rule or fact in the same `source` references the built-in `str` token, plain `"..."` strings are still
emitted as `str` tokens so you can capture route paths, keys, and messages while comments and verbatim strings
stay skipped!
:::

## Inline literals, word boundaries & priority

Exact text in double quotes needs no declaration:

- **Longest match wins:** `"=="` automatically beats `"="`, so `"a" "=" "b"` will not misfire inside `a == b`.
- **Automatic word boundaries:** Alphanumeric literals like `"if"` or `"route"` never match inside `iffy` or
  `router`.
- **Demand-driven registration:** A token class is only lexed when a rule or fact in that `source` references it.
  Unreferenced custom tokens, `newline`, and `str` are excluded per rule so one rule never interferes with another.

## All eight built-in token classes

ShipGuard uses every built-in token class across *OrderFlow*:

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

Balanced groups (`parens`, `braces`, `brackets`) honor comments and strings inside them and coexist safely with
flat literal delimiters like `"("`, `"{"`, and `"["` in the same `source`.

```rspot
source ConfigCheck from "**/*.flow" {
  ignore comments "#"

  warn ZERO_TIMEOUT
    forbid "timeout" "=" n:int
    where n < 1
    message "Timeout must be positive, got '{n}'."
}

test "Flags numeric zero including leading zeros." on ConfigCheck """
  timeout = 000
""" expect ZERO_TIMEOUT at 1

test "Allows positive timeout." on ConfigCheck """
  timeout = 30
""" expect none
```

## Define custom `token` declarations

Built-ins cannot describe hardcoded hexadecimal API keys or single-line free text. Declare a custom `token` inside
the owning `source`:

```rspot
source Secrets from "**/*.py" {
  preset python
  token hex_key = '0' 'x' ('0'..'9' | 'a'..'f' | 'A'..'F')+
  token secret_tail = (~'\n')*

  error HARDCODED_HEX_KEY
    forbid k:hex_key
    where k.length() >= 10
    message "Hardcoded hexadecimal key '{k}'."
    why "Load credentials from a secret manager instead."
}

test "Flags long hex secret." on Secrets """
  api_key = 0xdeadbeef12
""" expect HARDCODED_HEX_KEY at 1

test "Allows short hex literal." on Secrets """
  mask = 0x0f
""" expect none
```

Custom token expressions support:

- Single characters (`'a'`) and ranges (`'a'..'z'`, `'0'..'9'`)
- Negation (`~'\n'`)
- Alternation (`|`) and parenthesized grouping (`(...)`)
- Quantifiers: optional (`?`), zero or more (`*`), one or more (`+`)

::: warning Overlapping custom tokens fail at compile time
Two custom tokens with overlapping starting characters — or a custom token that can swallow a registered symbol
literal such as `:` or `.` — are rejected at compile time so rules cannot silently hide one another's matches.
:::

## Inspect the lexical surface with `tokenize`

Always run `tokenize` when a pattern unexpectedly misses:

```sh
rspot tokenize policies/rules.rspot services/orders/OrdersController.cs
rspot tokenize --show-ignored policies/rules.rspot services/orders/OrdersController.cs
```

Pass `--show-ignored` to include skipped `comment`, `string`, and `interpolation` spans in both the table and
summary. Seeing unknown whitespace is completely normal; investigate the **first unexpected non-whitespace gap**
between tokens that should have matched adjacently.

::: playground Try Part 2 concepts live
Open [`presets`](playground/?example=presets), [`ignore_strings`](playground/?example=ignore_strings),
[`timeout_limits`](playground/?example=timeout_limits), and [`hex_secrets`](playground/?example=hex_secrets).
:::

::: checkpoint Ready for Part 3
ShipGuard can now see through comments, strings, and interpolations while recognizing all eight built-in token
classes and custom hex literals. Next, we compose patterns, lookarounds, and safe automatic fixes!
:::
