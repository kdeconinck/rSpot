# How to Build a Rule (CLI)

You never have to guess an entire `.rspot` file in one shot. The secret is to treat the CLI like a **debugger**: run
what you have, read the *first* clue, add one small piece, and run again.

## The 3-Step Loop

1. **Run** — use `rspot tokenize`, `rspot parse`, or `rspot inspect` on a single sample file.
2. **Read the first clue** — look at the first `unknown` span, a missing match, a skipped-token count, or a missing
   field.
3. **Add only that piece** — fix one clue, re-run, and watch your output get cleaner.

## Goal

Suppose you have this small config file (`routes.conf`):

```text
# Public orders endpoint
route GET "/api/orders" {
  retries = 3;
  public = true;
}
```

And you want to warn whenever a route sets `public = true`.

## Stage 1 — Start With `rspot tokenize`

Create a file called `routes.rspot` that only selects `.conf` files and skips comments and strings:

```rspot
source Routes from "**/*.conf" {
  ignore comments "#"
  ignore strings "\""
}
```

Run `tokenize` on `routes.conf` (add `--no-color` if copying output into notes or scripts):

```sh
rspot tokenize --no-color routes.rspot routes.conf
```

Output (paths shortened for readability):

```text
KIND     LOCATION          SPAN    TEXT
unknown  routes.conf@1:25  24..35  \nroute GET
unknown  routes.conf@2:24  48..85  {\n  retries = 3;\n  public = true;\n}\n

Tokenized routes.conf: 0 token(s), 2 unknown span(s).
```

Notice what **already disappeared**:

- Line 1 (`# Public orders endpoint`) is gone because of `ignore comments "#"`.
- `"/api/orders"` is gone because of `ignore strings "\""`.

The only thing left is text you have not mentioned in any rule yet. Now add a `fact` (or a `forbid` rule) mentioning
the pieces you care about:

```rspot
source Routes from "**/*.conf" {
  ignore comments "#"
  ignore strings "\""

  fact Route match "route" verb:ident path:str "{"
}
```

Re-run `rspot tokenize`:

```text
KIND            LOCATION          SPAN    TEXT
unknown         routes.conf@1:25  24..25  \n
token("route")  routes.conf@2:1   25..30  route
unknown         routes.conf@2:6   30..31
ident           routes.conf@2:7   31..34  GET
unknown         routes.conf@2:10  34..35
str             routes.conf@2:11  35..48  "/api/orders"
unknown         routes.conf@2:24  48..49
token("{")      routes.conf@2:25  49..50  {
unknown         routes.conf@2:26  50..53  \n
ident           routes.conf@3:3   53..60  retries
unknown         routes.conf@3:10  60..68  = 3;\n
ident           routes.conf@4:3   68..74  public
unknown         routes.conf@4:9   74..77  =
ident           routes.conf@4:12  77..81  true
unknown         routes.conf@4:16  81..85  ;\n}\n

Tokenized routes.conf: 7 token(s), 8 unknown span(s).
```

Look how much rSpot did for you automatically:

- `"route"` became a keyword token (and will not accidentally match inside `router`).
- `GET` matched the built-in `ident` class.
- `"/api/orders"` matched the built-in `str` class even though `ignore strings "\""` is turned on.
- Whitespace, `=`, `3`, and `;` stay `unknown` — and **that is completely fine**. Unlike strict parser generators,
  rSpot skips unknown spans automatically between tokens.

> **Tip:** You only need custom `token` declarations (like `token hex = '0' 'x' ('0'..'9' | 'a'..'f' | 'A'..'F')+`)
> when built-ins (`ident`, `int`, `str`, `newline`) and literal strings do not cover what you need.

## Stage 2 — Check Pattern Matching With `rspot parse`

When you write a `forbid` rule, `rspot parse` shows every match as a tree and tells you how many tokens were skipped
by `...` wildcards.

Let's start with a `forbid` rule that captures the whole `{ ... }` body as a balanced group (`braces`) and checks
whether it contains `public = true`:

```rspot
source Routes from "**/*.conf" {
  ignore comments "#"
  ignore strings "\""

  warn NO_PUBLIC_ROUTE
    forbid "route" verb:ident path:str body:braces
    where body contains ("public" "=" "true")
    message "Route '{verb} {path.unquote()}' is marked public."
}
```

Run `rspot parse`:

```sh
rspot parse --no-color routes.rspot routes.conf
```

Output:

```text
NO_PUBLIC_ROUTE (Warn) routes.conf@2:1 [25..84]
├── token("route") 25..30 "route"
├── ident 31..34 "GET"
├── str 35..48 ""/api/orders""
└── braces 49..84 "{\n  retries = 3;\n  public = true;\n}"

Parsed routes.conf: 1 match(es), 0 token(s) skipped, 5 unknown span(s).
```

Every piece of the match is right there with its exact byte range and text:

- If a rule does **not** match, first check `rspot tokenize` to confirm the tokens exist in the exact order you
  wrote.
- If a rule uses `...`, `rspot parse` shows `skip (N token(s))` so you can see exactly what was skipped over.

> **Note:** `rspot parse` displays matches for `forbid` rules. To inspect `fact` records (used by `for each`,
> `unique`, and cross-file joins), use `rspot inspect` in the next stage.

## Stage 3 — Extract Facts & Check Them With `rspot inspect`

If you want to reuse the same parsed structure across multiple rules — or compare items across files — turn the
pattern into a `fact` with computed fields:

```rspot
source Routes from "**/*.conf" {
  ignore comments "#"
  ignore strings "\""

  fact Route match "route" verb:ident path:str body:braces {
    has_public = body contains ("public" "=" "true")
  }

  warn PUBLIC_ROUTE
    for each r in Route
    where r.has_public
    message "Route '{r.verb} {r.path.unquote()}' is marked public."
    why "Verify that unauthenticated access is intentional."
}
```

Run `rspot inspect`:

```sh
rspot inspect --no-color routes.rspot routes.conf
```

Output:

```text
Route routes.conf@2:1 [25..84]
├── body: "{\n  retries = 3;\n  public = true;\n}"
├── has_public: true (computed)
├── path: ""/api/orders""
└── verb: "GET"

Inspected routes.conf: 1 fact(s).
```

Now you can see every captured field (`verb`, `path`, `body`) and every computed field (`has_public`) before relying
on them in rules!

## Stage 4 — Lock It In With `rspot test` and `rspot analyze`

Add inline tests right at the bottom of `routes.rspot` — one for the case that should trigger, and one for the case
that should stay quiet:

```rspot
test "Flags a public route." on Routes """
  route GET "/api/orders" {
    public = true;
  }
""" expect PUBLIC_ROUTE at 1

test "Allows a private route." on Routes """
  route GET "/api/orders" {
    public = false;
  }
""" expect none
```

Run the tests:

```sh
rspot test --no-color routes.rspot
```

```text
[PASS]: Flags a public route.
[PASS]: Allows a private route.

Tests: 2 passed, 0 failed - Finished in 0.000 seconds.
```

Then run `rspot analyze` against the whole folder:

```sh
rspot analyze --no-color routes.rspot .
```

```text
[Warn]: routes.conf@2:1 - Route 'GET /api/orders' is marked public.

Analyzed 1 file(s): 0 error(s), 1 warning(s), 0 info - Analysis took 0.000 seconds.
```

## Quick Troubleshooting

When something surprises you, check these four things first:

1. **Zero matches even though the text is obviously there?**
   Run `rspot tokenize`. Check whether a comment or string rule skipped it, or whether another rule's literal
   operator (like `"=="` vs `"="`) claimed a longer span.
   (Balanced groups like `parens`, `braces`, and `brackets` match structurally over flat delimiter tokens, and
   exact literals like `"foo"` also satisfy built-in `ident` matches — so rules no longer shadow each other there.)
2. **A `forbid` rule reports on the wrong line next to a similar item?**
   Remember that flat `...` skips tokens up to the next matching anchor without counting parentheses or braces.
   Use a balanced group (`parens`, `braces`, `brackets`) or an explicit repeating pattern instead.
3. **Syntax error on `excluding`?**
   On a rule, `excluding "..."` goes **after** `forbid` (or at the source level right after `from "..."`).
4. **Confusing `rspot parse` output with `rspot inspect`?**
   `rspot parse` shows `forbid` and `fact` pattern matches (with captures and `where` outcomes). Use `rspot inspect`
   for evaluated fact fields, derived facts, and cross-file traces.

## Next Steps

- Walk through the **[Complete Tutorial](tutorial/01-overview.md)** to build realistic JSON, policy, and C# rule
  suites from scratch.
- Check **[What's Supported](supported-features.md)** for every keyword, helper, operator, and known limitation.
