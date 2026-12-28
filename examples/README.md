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
