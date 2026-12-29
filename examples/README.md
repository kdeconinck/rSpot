# rSpot Examples

All commands below are run from the `app/` directory.

## `presets-demo` (`test`, `analyze`, `tokenize`, `parse` & `inspect`)

Demonstrates optional JSON, C#, and Python presets, JSON member extraction, and language-specific skipping:

```sh
cargo run -- test ../examples/presets-demo/rules.rspot
cargo run -- analyze ../examples/presets-demo/rules.rspot ../examples/presets-demo --no-cache
cargo run -- inspect ../examples/presets-demo/rules.rspot ../examples/presets-demo/sample.json
```

## `no-todo` (`analyze` & `test`)

Run analysis:

```sh
cargo run -- analyze ../examples/no-todo/rules.rspot ../examples/no-todo/sample
```

Run its inline tests:

```sh
cargo run -- test ../examples/no-todo/rules.rspot
```

Expected behavior:

- Scans all `.txt` files recursively (`clean.txt`, `nested/checklist.txt`, `notes.txt`).
- Skips `ignored.md`.
- Prints aligned `[Warn]` and `[Error]` findings and exits with code `1` (due to `NO_FIXME`).

## `tokenize-demo` (`tokenize` & `test`)

Inspect the token stream and unknown spans (showing skipped comments, plain/verbatim strings, an interpolated string
expression, a custom `hex` token, and balanced `parens`):

```sh
cargo run -- tokenize ../examples/tokenize-demo/rules.rspot ../examples/tokenize-demo/sample.cs
```

Run its inline tests:

```sh
cargo run -- test ../examples/tokenize-demo/rules.rspot
```

## `parse-demo` (`parse` & `test`)

Inspect matched pattern trees, skipped-token counts for flat `...` wildcards, and balanced `braces`:

```sh
cargo run -- parse ../examples/parse-demo/rules.rspot ../examples/parse-demo/sample.js
```

Run its inline tests:

```sh
cargo run -- test ../examples/parse-demo/rules.rspot
```

## `patterns-demo` (`analyze`, `parse` & `test`)

Demonstrates alternation, quantifiers, reusable `pattern` declarations, named captures, `where` clauses, string
helpers, `message`/`why` interpolation, scoped `does not contain`, and nested `match`:

```sh
cargo run -- analyze ../examples/patterns-demo/rules.rspot ../examples/patterns-demo/sample
cargo run -- parse ../examples/patterns-demo/rules.rspot ../examples/patterns-demo/sample/Program.cs
cargo run -- test ../examples/patterns-demo/rules.rspot
```

## `inspect-demo` (`inspect`, `analyze` & `test`)

Demonstrates `fact` declarations, computed fields, `for each` rules, cross-file `unique` checks, and `rspot inspect`:

```sh
cargo run -- inspect ../examples/inspect-demo/rules.rspot ../examples/inspect-demo/sample/users.api
cargo run -- analyze ../examples/inspect-demo/rules.rspot ../examples/inspect-demo/sample
cargo run -- test ../examples/inspect-demo/rules.rspot
```

## `multi-file-demo` (`test`)

Demonstrates multiple `source` blocks, top-level cross-source `require`/`forbid matching` joins, and multi-file
`test` blocks:

```sh
cargo run -- test ../examples/multi-file-demo/rules.rspot
```

## `defines-demo` (`plan`, `inspect`, `analyze` & `test`)

Demonstrates top-level `define` named expressions shared across `import`, called in computed fields, `where`, and
`unless`, and expanded in `rspot plan`:

```sh
cargo run -- plan ../examples/defines-demo/rules.rspot
cargo run -- inspect ../examples/defines-demo/rules.rspot ../examples/defines-demo/sample
cargo run -- analyze ../examples/defines-demo/rules.rspot ../examples/defines-demo/sample --no-cache
cargo run -- test ../examples/defines-demo/rules.rspot
```

## `files-demo` (`plan` & `analyze`)

Demonstrates top-level `files` named file sets shared across `import`, extended with per-source `excluding` globs,
and shown resolved in `rspot plan`:

```sh
cargo run -- plan ../examples/files-demo/rules.rspot
cargo run -- analyze ../examples/files-demo/rules.rspot ../examples/files-demo/sample --no-cache
```

## `json-config-suite` (`analyze` & `test`)

Real-world JSON configuration suite checking for missing `appsettings.Development.json` companion files per directory
and banned nested keys under `"Security"` across a multi-folder fixture repository:

```sh
cargo run -- analyze ../examples/json-config-suite/rules.rspot ../examples/json-config-suite/repo
cargo run -- test ../examples/json-config-suite/rules.rspot
```

Expected behavior:

- Analyzes 8 JSON files across 5 service directories (`auth`, `billing`, `catalog`, `notifications`, `orders`).
- Flags missing companion files in `services/billing` and `services/notifications`.
- Flags banned `"AllowPlainText"` nested under `"Security"` in `services/billing` and `services/orders`, while
  ignoring the same key under `"Examples"` in `services/catalog`.
- Exits with code `1` due to the 2 `BANNED_NESTED_KEY` errors.

## `policy-suite` (`analyze` & `test`)

Real-world declarative policy DSL suite checking package-scoped rule name collisions, unused imports, and filename
conventions across a multi-package fixture repository:

```sh
cargo run -- analyze ../examples/policy-suite/rules.rspot ../examples/policy-suite/repo
cargo run -- test ../examples/policy-suite/rules.rspot
```

Expected behavior:

- Analyzes 6 `.policy` files across 4 package directories (`audit`, `auth`, `billing`, `reporting`).
- Flags the duplicate `allow_admin` rule inside `policies/billing` while allowing the same name in `policies/auth`.
- Flags unused imports `metrics` and `audit` in `policies/billing`, ignoring string and comment mentions.
- Flags invalid filenames `Credits.policy` and `exports.policy` (must be lowercase and end with `_policy.policy`).
- Exits with code `1` due to the `DUPLICATE_RULE` error.

## `app-code-suite` (`analyze` & `test`)

Real-world C# application code suite checking style conventions, missing `SuppressMessage` justifications, required
minimal-API chained calls, and unique route registration across modules:

```sh
cargo run -- analyze ../examples/app-code-suite/rules.rspot ../examples/app-code-suite/repo
cargo run -- test ../examples/app-code-suite/rules.rspot
```

Expected behavior:

- Analyzes 5 C# files across `Users`, `Orders`, `Billing`, `Health`, and `Tests`, excluding `Generated`.
- Flags `Console.WriteLine` in `Orders` and `DateTime.Now` in `Billing` and inside an interpolated string in `Health`,
  while ignoring comments, plain/verbatim strings, and `Tests`.
- Flags missing `Justification` on line 8 and blank `Justification` on line 9 in `Billing`.
- Flags missing auth policy and missing `.WithTags(...)` on routes in `Orders`, while allowing `.AllowAnonymous()`.
- Flags duplicate `MapGet /users` registration across `Billing` and `Users`, while allowing `MapPost /users`.
- Exits with code `1` due to the `DUPLICATE_ROUTE` error.
