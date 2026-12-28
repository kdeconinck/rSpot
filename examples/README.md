# rSpot Examples

All commands below are run from the `app/` directory.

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

> Note: `rspot analyze` currently evaluates the first `source` block only; cross-source joins are executed via
> `rspot test`.
