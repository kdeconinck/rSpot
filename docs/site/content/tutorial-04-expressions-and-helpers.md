# Part 4: Expressions, Quantifiers & String Helpers

Patterns locate structure; expressions decide whether that structure follows *OrderFlow's* conventions. This chapter
covers **every operator**, precedence rules, `format()`, scoped pattern checks, balanced-list and pattern-match
quantifiers, `has_comment()`, and **all 16 string helper methods**.

::: playground Open Part 4 in the Playground
Load **[ShipGuard · Part 4 ↗](playground/?example=shipguard_part_4)** to experiment with operators, quantifiers,
`count()`, `has_comment()`, and string helpers live on *OrderFlow*.
:::

## Operators and precedence

From highest precedence to lowest:

1. Method calls (`.method(...)`) and parenthesized sub-expressions
2. Unary negation (`!`)
3. Checked integer addition/subtraction (`+`, `-`) and string concatenation (`+`)
4. Comparisons (`==`, `!=`, `<`, `<=`, `>`, `>=`), set membership (`in`, `not in`), and `contains` /
   `does not contain`
5. Short-circuit logical AND (`&&`)
6. Short-circuit logical OR (`||`)

::: note Integer vs text captures
Captures matched by the `int` token compare **numerically** with `<`, `<=`, `>`, `>=` (so `"007"` is `7`, not text
sorting before `"10"`) and support checked `+` and `-`. Their raw text is still preserved in `==`/`!=`, `in`, join
keys, `unique`, `group`, messages, and string helpers. Values exceeding `i64` or integer overflow fail loudly with
an evaluation error. `*`, `/`, and `%` are not supported.
:::

```rspot
source ExprDemo from "**/*.flow" {
  ignore comments "#"

  warn BAD_REGION
    forbid "region" "=" region:str
    where region.unquote() not in ("eu-west-1", "eu-central-1", "us-east-1")
    message "Region '{region.unquote()}' is not approved."

  warn BAD_SPAN
    forbid "block" body:braces
    where (body.length() > 120) || (body.includes("TODO") && !body.includes("TRACKED"))
    message "Block violates size or untracked-TODO rule."

  error RETRY_LIMIT
    forbid "retries" "=" n:int
    where n + 1 > 6
    message "Retry count {n} exceeds maximum of 5."
}

test "Flags unapproved region." on ExprDemo """
  region = "ap-south-1"
""" expect BAD_REGION at 1

test "Flags excessive retries." on ExprDemo """
  retries = 6
""" expect RETRY_LIMIT at 1

test "Allows approved settings." on ExprDemo """
  region = "eu-west-1"
  retries = 3
""" expect none
```

## Build dynamic strings with `format(...)`

Plain `"..."` strings stay **strictly literal** so route parameters like `"/orders/{id}"` are never corrupted. When
you intentionally want template interpolation inside an expression or computed field, call `format(...)`:

```rspot
source LabelDemo from "**/*.api" {
  ignore comments "//"

  fact Endpoint match verb:ident path:str {
    label = format("{verb} {path.unquote()} ({{v1}})")
  }

  info CHECK_ADMIN
    for each e in Endpoint
    where e.label.includes("/admin")
    message "Admin endpoint registered: {e.label}."
}

test "Formats endpoint label with escaped braces." on LabelDemo """
  GET "/admin/users"
""" expect CHECK_ADMIN at 1
```

Escape literal braces inside `format(...)`, `message`, and `why` with `{{` and `}}`. Square brackets `[` and `]`
are plain text. Unknown placeholders fail at compile time with an exact source location.

## Scoped pattern checks & `count(target, pattern)`

When a capture holds a balanced group (`parens`, `braces`, `brackets`) or a repeating chain, inspect strictly inside
it:

- **`target contains <pattern>`** / **`target does not contain <pattern>`** — boolean sub-pattern check.
- **`count(target, <pattern>)`** — counts non-overlapping matches inside `target` as an integer.

Both strip outer `()`/`{}`/`[]` delimiters and honor `ignore comments` and `ignore strings`.

```rspot
source AsyncDemo from "**/*.cs" {
  preset csharp

  warn ASYNC_WITHOUT_AWAIT
    forbid "async" ident ident parens body:braces
    where count(body, "await") == 0
    message "Async method has no 'await' inside its body."

  warn TOO_MANY_AWAITS
    forbid "async" "Task" ident parens body:braces
    where count(body, "await") > 2
    message "Consider splitting this async method with too many awaits."
}

test "Flags async method without await." on AsyncDemo """
  async Task Load() { return; }
""" expect ASYNC_WITHOUT_AWAIT at 1

test "Allows async method with await." on AsyncDemo """
  async Task Load() { await Fetch(); }
""" expect none
```

## Balanced-list & pattern-match quantifiers

*OrderFlow's* C# methods contain nested generics like `Dictionary<string, List<int>>`. Naive comma splitting breaks
immediately — rSpot's balanced-group helpers split strictly at depth `0`:

- **`all <var> in <target> by "<sep>" (<expr>)`** — true if `<expr>` holds for every item (vacuously `true` if empty)
- **`any <var> in <target> by "<sep>" (<expr>)`** — true if `<expr>` holds for at least one item
- **`none <var> in <target> by "<sep>" (<expr>)`** — true if `<expr>` holds for no item
- **`item(<target>, "<sep>", <index>)`** — 0-based item (negative counts from the end; `""` if out of range)
- **`item_count(<target>, "<sep>")`** — count of non-empty top-level items as an integer

And for non-overlapping **pattern matches** inside a capture or field, use `matching`:

- **`all|any|none <var> in <target> matching (<pattern>) (<expr>)`** — binds `<var>` to each matched slice and any
  guaranteed named capture `<cap>` inside `<pattern>` to `<var>.<cap>`!

```rspot
source ParamsDemo from "**/*.cs" {
  preset csharp

  warn UNSAFE_PARAM
    forbid "public" ident ident params:parens
    where any p in params by "," (p.startsWith("object "))
    message "Avoid untyped 'object' parameter."

  warn TOO_MANY_PARAMS
    forbid "public" "void" ident params:parens
    where item_count(params, ",") > 4
    message "Method declares too many parameters."

  warn BAD_ANNOTATION
    forbid "rule" name:ident body:braces
    where any hit in body matching ("tag" "=" val:str) (hit.val.unquote() == "")
    message "Rule '{name}' contains an empty tag value."
}

test "Ignores commas inside generic type arguments." on ParamsDemo """
  public void Save(Dictionary<string, int> map, string id) {}
""" expect none

test "Flags untyped object parameter." on ParamsDemo """
  public void Save(object payload) {}
""" expect UNSAFE_PARAM at 1

test "Flags empty tag inside rule body." on ParamsDemo """
  rule Check { tag = "" }
""" expect BAD_ANNOTATION at 1
```

## Detect comments inside a block with `has_comment`

`has_comment(<target>)` returns `true` when `<target>` contains a comment matching the source's `ignore comments`
rules — while respecting `ignore strings` and interpolation holes (returns `false` if no `ignore comments` exist):

```rspot
source CommentDemo from "**/*.cs" {
  preset csharp

  warn EMPTY_CATCH
    forbid "catch" body:braces
    where body.compact() == "{}" && !has_comment(body)
    message "Empty catch block must explain why the error is ignored."
}

test "Flags silent empty catch." on CommentDemo """
  catch {}
""" expect EMPTY_CATCH at 1

test "Allows documented empty catch." on CommentDemo """
  catch { /* intentionally ignored */ }
""" expect none
```

## All 16 string helper methods

Every helper works in `where` clauses, computed fields, `define` bodies, and (with literal arguments) templates:

| Method | Behavior | Example output |
| --- | --- | --- |
| `.unquote()` | Strips matching `"`, `'`, or `` ` `` | `'"/orders"'.unquote()` → `"/orders"` |
| `.trim()` | Trims leading & trailing whitespace | `"  hi  ".trim()` → `"hi"` |
| `.lower()` | Lowercases text | `"GET".lower()` → `"get"` |
| `.startsWith("p")` | Prefix check (boolean) | `"/api/v1".startsWith("/api")` → `true` |
| `.endsWith("s")` | Suffix check (boolean) | `"/users/".endsWith("/")` → `true` |
| `.compact()` | Removes all whitespace | `"a . b".compact()` → `"a.b"` |
| `.first("sep")` | Text before first `"sep"` | `"a.b.c".first(".")` → `"a"` |
| `.last("sep")` | Text after last `"sep"` | `"a.b.c".last(".")` → `"c"` |
| `.parts("sep")` | Count of `"sep"`-separated parts (int) | `"a.b.c".parts(".")` → `3` |
| `.part("sep", n)` | `n`-th part (0-based, negative from end) | `"a.b.c".part(".", -1)` → `"c"` |
| `.includes("sub")` | Substring check (boolean) | `"rawsql".includes("sql")` → `true` |
| `.length()` | Character count (not bytes; int) | `"café".length()` → `4` |
| `.replace("a", "b")` | Replaces every `"a"` with `"b"` | `"http://x".replace("http://", "https://")` |
| `.matches("pat")` | Full-text wildcard (`*` incl. `/`, `?`) | `"https://a/b".matches("https://*")` → `true` |
| `.resolvePath(base)` | Normalizes relative path against `base` | `"../m.t".resolvePath("a/b")` → `"a/m.t"` |
| `.indent(prefix)` | Prepends `prefix` to non-empty lines | `"a\n\nb".indent("  ")` → `"  a\n\n  b"` |

::: tip `.resolvePath(base)` edge cases
Backslashes become `/`, `.` and `..` collapse, leading `..` is preserved when escaping root (so it never falsely
matches a repo file), and absolute paths (`/x`, `C:\x`, `\\srv\share\x`) and URLs (`https://...`) ignore `base`.
Zero filesystem access!
:::

::: playground Try Part 4 concepts live
Explore [`comparisons`](playground/?example=comparisons), [`booleans`](playground/?example=booleans),
[`allowed_regions`](playground/?example=allowed_regions), [`block_length`](playground/?example=block_length),
[`route_labels`](playground/?example=route_labels), [`async_without_await`](playground/?example=async_without_await),
[`method_parameters`](playground/?example=method_parameters), [`endpoint_naming`](playground/?example=endpoint_naming),
and [`resolve_path`](playground/?example=resolve_path).
:::

::: checkpoint Ready for Part 5
You now master every expression operator, quantifier, `has_comment`, `format`, and string helper. Next, we turn
matches into structured `fact` records and enforce contracts **across files and languages**.
:::
