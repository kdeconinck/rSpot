# Troubleshooting

Find the earliest stage where reality differs from your expectation. A missing token or fact is almost always faster
to diagnose than a missing repository-wide finding.

## Quick symptom matrix

| Symptom | First step | Likely cause |
| --- | --- | --- |
| Zero findings | Check globs & exit code | Path missed `from`/`excluding`, or run failed (`ok: false` / stderr). |
| Missing tokens | `rspot tokenize --show-ignored` | Unreferenced token, ignored span, or unknown gap. |
| Match spillover | `rspot parse` | Flat `...` crossed delimiter; use balanced groups or nested `match`. |
| Empty parse tree | `rspot inspect` | `parse` shows patterns; `for each`/`unique`/`group` use facts. |
| Join mismatch | `rspot inspect <def> <dir>` | Raw quotes, case, or missing `file.path`/`file.dir` key. |
| Wrong test line | Check dedent & rules | Snippets dedent; `expect RULE at N` allows one finding total. |
| Browser edits disappeared | Export ZIP before reload | Playground workspaces stay in memory only. |

## No findings at all

Check the selected input paths against `from` and `excluding`. Globs are relative to the analysis root, not the
`.rspot` file. In the playground, virtual paths matter just as much as contents — `sample.txt` will not enter a
source selecting `**/*.cs`.

Then distinguish a clean result from an engine error. CLI failures go to stderr with exit `1`; the browser API
returns `ok: false`; playground tabs show errors with an `!` counter.

## Tokens are missing or unexpected

Run `rspot tokenize --show-ignored` on the smallest failing input. Token classes are registered on demand: an empty
source does not expose a full language lexer. Capturing `str` keeps ordinary quoted strings visible even when
`ignore strings` is configured; `ignore comments ... except ...` exposes whole doc comments as `doc_comment`.

::: warning Overlapping custom tokens fail at compile time
Two custom `token` definitions with overlapping starting characters — or one that can swallow a registered symbol
literal like `:` or `.` — are rejected at compile time. Narrow their character ranges instead of adding catch-all
tokens.
:::

- Longest match wins (`"=="` beats `"="`).
- Alphanumeric literals obey automatic word boundaries (`"if"` never matches inside `iffy`).
- Ignored comments are allowed between adjacent required tokens; ignored strings and unknown text are not.

## A match crosses into the next declaration

Flat `...` skips tokens until its next anchor without balancing delimiters. Capture `parens`, `braces`, or
`brackets` first and inspect inside that scope with `contains`, `count(target, pattern)`, quantifiers, or nested
`match`. See the [debugger lab](debugger.md#why-balanced-groups-matter) for a visual comparison.

## A join or duplicate check is wrong

Inspect both record types with `rspot inspect <def> <dir>`. Compare exact field values — captured strings retain
their surrounding quotes until you call `.unquote()`. Include `file.path` or `file.dir` in the key when the rule
should be file-local or directory-local.

- `require` flags left facts with **no** matching right key.
- `forbid matching` flags left facts that **do** have a matching right key.
- Self-matches are automatically excluded when both sides reference the same `Source.Fact`.

## An evaluation error appears

Evaluation errors fail loudly instead of silently passing. Read the named subject and location:

- Overflow or non-integer values in `<`/`<=`/`>`/`>=`, checked `+`/`-`, or `sum(...)`.
- Cyclic `resolve(...)` expansion or recursion exceeding depth `16`.
- Unbound captures used in `where`, `report`, `message`, `why`, or `fix` (for example, a capture declared in only
  one branch of an alternation).
- Non-UTF-8 input files (all CLI commands and `rspot-wasm` require strict UTF-8).

## An import cannot be found

Import paths resolve relative to the importing `.rspot` file. Keep source names unique across the suite, and avoid
cycles. In the playground, renaming a definition file does **not** rewrite `import` strings — update them manually.
Use ZIP import for nested rule folders because ordinary file pickers strip parent directories.

## A test reports the wrong line

Triple-quoted snippets are automatically dedented before running; line `1` is the first content line. Keep one
expectation per test block (`expect RULE at N` fails if a second diagnostic fires). For repository-level
`require any` rules, omit `at <line>` and write `expect RULE`.

## Accurate current boundaries

::: note What rSpot v1.7.0 does — and does not — include
rSpot **does** support safe `--fix` edits, inline `spot:ignore` suppressions, rule `tags` with
`--select`/`--ignore`/`--severity`, content-fingerprinted baselines, `transitive` reachability with `max depth`,
`union`, `resolve()`, `sum()`, `doc_comment`, `has_comment()`, shared top-level `pattern` declarations, and
pattern-match quantifiers.

What rSpot does **not** implement today:
- Compiler type inference or semantic symbol/alias resolution across types.
- Arithmetic multiplication, division, or modulo (`*`, `/`, `%`).
- Numeric aggregations `min` and `max`.
- Full C# raw string literals or Python f-string / raw-string escape modeling in the bundled presets.
- General lexical scope lookup (`parent.*` applies only to `forbid ... within`).
:::

Model the observable text structure you can inspect, and combine explicit facts with joins for cross-file
relationships. For a step-by-step diagnosis walkthrough, open [the debugger lab](debugger.md) or
[Part 7 of the ShipGuard tutorial](tutorial-07-testing-and-debugging.md).
