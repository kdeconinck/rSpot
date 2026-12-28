# Complete Tutorial — Part 5: Testing, Debugging & Running

You now have three complete real-world suites under your belt. This final part wraps up the day-to-day workflow for
testing rules, debugging surprises, and running rSpot in scripts or CI.

## 1. Writing Reliable Inline Tests

Keep tests right beside your rules in the same `.rspot` file so anyone changing a rule can verify it immediately.

### Single-file tests

Use `test "<name>" on <source> """ ... """` for single-file rules (`forbid`, `for each`):

```rspot
test "Flags DateTime.Now inside an interpolated string." on CSharp """
  var label = $"at-{DateTime.Now}";
""" expect NO_DATETIME_NOW at 1

test "Allows clean code." on CSharp """
  var now = DateTime.UtcNow;
""" expect none
```

- Triple-quoted snippets are **automatically dedented** based on their shared indentation, so you can indent tests
  neatly.
- Line numbers in `expect RULE at <line>` are 1-based relative to the dedented snippet.
- Each `test` block supports **one** `expect` clause (`expect RULE at <line>` requires exactly one diagnostic in
  total). Add a second `test` block when you want to verify another rule or line.

### Multi-file tests

Use `file "<path>" = """ ... """;` for `unique`, top-level joins, and `excluding` rules:

```rspot
test "Allows identical paths with different HTTP verbs." {
  file "src/Users/UsersEndpoints.cs" = """
    app.MapGet("/users", ListUsers).WithTags("Users").RequireAuthorization();
    app.MapPost("/users", CreateUser).WithTags("Users").RequireAuthorization();
  """;
  expect none
}

test "Excludes DateTime.Now in Tests folders." {
  file "src/Tests/ClockTests.cs" = """
    var now = DateTime.Now;
  """;
  expect none
}
```

## 2. Which Debugging Command Should I Run?

| Question | Command |
| --- | --- |
| "Did my `ignore` rule skip comments/strings? What tokens did rSpot see?" | `rspot tokenize <def> <file>` |
| "Why did my `forbid` rule match (or skip) this line?" | `rspot parse <def> <file>` |
| "What facts, fields, and computed values were extracted?" | `rspot inspect <def> <file>` |
| "Do all my rule examples still pass?" | `rspot test <def>` |
| "What does the whole repository report?" | `rspot analyze <def> <dir>` |

## 3. Running rSpot in Scripts & Basic CI

Build the release binary once and call both `test` and `analyze`:

```sh
cd app && cargo build --release
./target/release/rspot test --no-color ../rules.rspot
./target/release/rspot analyze --no-color ../rules.rspot ../src
```

Exit codes are simple and script-friendly:

- **`rspot test`**: returns `0` when every test passes, `1` if any test fails or the definition cannot be loaded.
- **`rspot analyze`**: returns `0` when there are zero `error` findings (`warn` and `info` still print!), `1` when
  there is at least one `error` finding or a file/definition error.

Colors turn off automatically when stdout is piped or redirected (and when `NO_COLOR` is set to a non-empty value).
Pass `-n` or `--no-color` whenever you want to guarantee plain text.

## 4. Common Mistakes & Quick Fixes

- **`expected 'forbid', found 'excluding'`**
  Put `excluding "<glob>"` **after** `forbid`, not before it.
- **`unexpected trailing token ','` in a `test` block**
  Use one `expect RULE at <line>` (or `expect none`) per `test` block.
- **Custom tokens overlap at starting character or swallow a symbol literal**
  Make custom `token` definitions disjoint or restrict their character classes so they cannot swallow other rules'
  symbols.
- **Evaluation error in `analyze` / `test` / `inspect`**
  Check the failing rule or `Fact.field` name printed in stderr (e.g. a non-boolean `where` predicate or invalid
  comparison) and fix the expression — rSpot fails with exit code `1` instead of ignoring it.
- **Flat `...` matches onto the next line**
  Replace `"(" ... ")"` with a balanced group (`parens`) or an explicit repeating pattern like `named_arg*`.
- **`rspot parse` prints `0 match(es)` for a `fact` rule**
  `rspot parse` only shows `forbid` rules — run `rspot inspect` instead.
- **Partial capture error inside `(a:ident | "none")`**
  Every branch of an alternation must bind the same capture name, or move the capture outside the group.

## Where to Go Next

- Browse **[What's Supported](../supported-features.md)** for the full reference table and list of features not yet
  built.
- Run all bundled demos listed in **[examples/README.md](../../examples/README.md)**.
- Track remaining planned work (standalone binary releases, `min`/`max`/`sum`, suppressions, baselines, and CLI
  filters) in **[ROADMAP.md](../../ROADMAP.md)**.
