# Part 4: Expressions, Quantifiers & String Helpers

Patterns locate structure; expressions decide whether that structure follows *OrderFlow's* rules. In this chapter
you will create `policies/expressions.rspot` to inspect `services/orders/routes.flow` and
`services/orders/OrdersController.cs` using set membership, checked integer math, pattern-match quantifiers,
balanced-list quantifiers, `count()`, `has_comment()`, and string helper methods.

::: playground Compare against the Part 4 checkpoint
Keep building from Part 3, or load **[ShipGuard · Part 4 ↗](playground/?example=shipguard_part_4)** to inspect
the finished files for this chapter.
:::

## Step 1: Create `policies/expressions.rspot` for `.flow` rules

Look at these lines in `services/orders/routes.flow`:

- Line 3: `region = "ap-south-1"` (not in approved AWS regions)
- Line 5: `retries = 6` (`6 + 1 > 6`, exceeds maximum of 5)
- Line 14: `rule Check { tag = "" }` (empty tag nested inside a `{...}` block)

1. Click **`+`** next to **RULE DEFINITIONS** and create `policies/expressions.rspot`.
2. Add the `FlowExprs` source:

```rspot title="policies/expressions.rspot"
// policies/expressions.rspot — Part 4: Operators, quantifiers, has_comment.

source FlowExprs from "**/*.flow" {
  ignore comments "#"

  warn BAD_REGION
    forbid "region" "=" region:str
    where region.unquote() not in ("eu-west-1", "eu-central-1", "us-east-1")
    message "Region '{region.unquote()}' is not approved."
    tags "compliance"

  error RETRY_LIMIT
    forbid "retries" "=" n:int
    where n + 1 > 6
    message "Retry count {n} exceeds maximum of 5."
    tags "reliability"

  warn EMPTY_RULE_TAG
    forbid "rule" name:ident body:braces
    where any hit in body matching ("tag" "=" val:str) (hit.val.unquote() == "")
    message "Rule '{name}' contains an empty tag value."
    tags "hygiene"
}
```

**What this step is doing:**

- **`BAD_REGION`** strips quotes with `.unquote()` and checks tuple membership with `not in (...)`.
- **`RETRY_LIMIT`** performs checked integer arithmetic (`n + 1 > 6`) on an `int` capture. Values exceeding `i64`
  or overflowing fail loudly at evaluation time (`*`, `/`, and `%` are not supported).
- **`EMPTY_RULE_TAG`** uses a **pattern-match quantifier**: `any hit in body matching ("tag" "=" val:str) (...)`.
  It scans non-overlapping matches inside the balanced `body:braces` block and exposes each capture as
  `hit.<capture>` (`hit.val`).

Operator precedence from highest to lowest:

1. Method calls (`.method(...)`) and parenthesized sub-expressions
2. Unary negation (`!`)
3. Checked integer addition/subtraction (`+`, `-`) and string concatenation (`+`)
4. Comparisons (`==`, `!=`, `<`, `<=`, `>`, `>=`), `in` / `not in`, and `contains` / `does not contain`
5. Short-circuit logical AND (`&&`)
6. Short-circuit logical OR (`||`)

::: tip Need dynamic strings inside expressions? Use `format(...)`
Plain `"..."` strings stay **strictly literal** so route parameters like `"/orders/{id}"` are never corrupted.
When you intentionally want interpolation inside an expression or computed field, call
`format("{verb} {path.unquote()} ({{v1}})")`. Escape literal braces with `{{` and `}}`.
:::

## Step 2: Add C# quantifier, `count()`, and `has_comment()` rules

Now look at lines 16–18 of `services/orders/OrdersController.cs`:

```csharp
  public void Save(object payload, Dictionary<string, int> meta) {}   // line 16
  async Task Load() { return; }                                       // line 17
  catch {}                                                            // line 18
```

Notice the comma inside `Dictionary<string, int>` on line 16 — naive string splitting would break right through the
generic type argument! Append `CSharpExprs` to `policies/expressions.rspot`:

```rspot title="policies/expressions.rspot"
source CSharpExprs from ProductionCode excluding "**/Generated/**" {
  preset csharp

  warn UNSAFE_PARAM
    forbid "public" ident ident params:parens
    where any p in params by "," (p.startsWith("object "))
    message "Avoid untyped 'object' parameter."
    tags "safety"

  warn ASYNC_WITHOUT_AWAIT
    forbid "async" ident ident parens body:braces
    where count(body, "await") == 0
    message "Async method has no 'await' inside its body."
    tags "reliability"

  warn EMPTY_CATCH
    forbid "catch" body:braces
    where body.compact() == "{}" && !has_comment(body)
    message "Empty catch block must explain why the error is ignored."
    tags "reliability"
}
```

**What this step is doing:**

- **`UNSAFE_PARAM`** uses a **balanced-list quantifier** (`any p in params by "," (...)`). It splits `params`
  strictly at depth `0`, so `Dictionary<string, int> meta` stays one item while `object payload` matches
  `p.startsWith("object ")`.
  - Also available: `all <v> in <t> by "<sep>" (<e>)` (vacuously `true` when empty),
    `none <v> in <t> by "<sep>" (<e>)`, `item(<t>, "<sep>", <idx>)`, and `item_count(<t>, "<sep>")`.
- **`ASYNC_WITHOUT_AWAIT`** uses `count(body, "await") == 0` to count non-overlapping matches strictly inside
  `body:braces`, stripping outer braces and honoring `ignore comments` and `ignore strings`.
  (For boolean checks, use `target contains <pattern>` / `target does not contain <pattern>`.)
- **`EMPTY_CATCH`** strips whitespace with `.compact()` and checks `!has_comment(body)`. If someone writes
  `catch { /* intentional */ }`, `has_comment(body)` returns `true` and the rule stays silent.

## Step 3: Import `policies/expressions.rspot` in `rules.rspot`

```rspot title="rules.rspot"
// ShipGuard · Part 4: Expressions, quantifiers & string helpers
import "policies/shared.rspot"
import "policies/expressions.rspot"
```

## Step 4: Verify all 6 findings

Open **Findings** (or run `rspot analyze rules.rspot . --no-cache`). You should see **6 findings**
(`1` error, `5` warnings) across `routes.flow` and `OrdersController.cs` (both in `services/orders/`):

| Rule | Location | Message |
| --- | --- | --- |
| `RETRY_LIMIT` | `routes.flow@5:1` | Retry count 6 exceeds maximum of 5. |
| `ASYNC_WITHOUT_AWAIT` | `OrdersController.cs@17:3` | Async method has no 'await' inside its body. |
| `BAD_REGION` | `routes.flow@3:1` | Region 'ap-south-1' is not approved. |
| `EMPTY_CATCH` | `OrdersController.cs@18:3` | Empty catch block must explain why the error is ignored. |
| `EMPTY_RULE_TAG` | `routes.flow@14:1` | Rule 'Check' contains an empty tag value. |
| `UNSAFE_PARAM` | `OrdersController.cs@16:3` | Avoid untyped 'object' parameter. |

Try editing `services/orders/OrdersController.cs` line 18 to `catch { /* ignored */ }` in the Playground and watch
`EMPTY_CATCH` disappear instantly!

## Reference: all 16 string helper methods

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
Backslashes become `/`, `.` and `..` collapse, leading `..` stays preserved when escaping root, and absolute paths
(`/x`, `C:\x`, `\\srv\share\x`) and URLs (`https://...`) ignore `base` — zero filesystem access.
:::

::: playground Explore standalone Part 4 examples
Try [`comparisons`](playground/?example=comparisons), [`booleans`](playground/?example=booleans),
[`allowed_regions`](playground/?example=allowed_regions), [`block_length`](playground/?example=block_length),
[`route_labels`](playground/?example=route_labels), [`async_without_await`](playground/?example=async_without_await),
[`method_parameters`](playground/?example=method_parameters), [`endpoint_naming`](playground/?example=endpoint_naming),
and [`resolve_path`](playground/?example=resolve_path).
:::

::: checkpoint Part 4 complete — ready for Part 5
`policies/expressions.rspot` now catches **6 findings** across `.flow` and `.cs` using operators, quantifiers,
`count()`, and `has_comment()`. Next, you extract structured `fact` records and enforce contracts **across files**.
:::
