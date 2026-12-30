# CLI reference

The CLI has six commands. Explain a policy's execution order with `plan`; debug an input with `tokenize`, `parse`,
or `inspect`; verify inline fixtures with `test`; enforce the policy across a directory with `analyze`.

To try the current release with Docker:

```sh
docker run --rm ghcr.io/kdeconinck/rspot:v1.7.0 --help
```

See [Start with Docker](installation.md#start-with-docker) to mount your files and run these commands against
[your first policy](first-policy.md). Use `v1.7.0` explicitly; no `latest` tag is published.

## Analyze a directory

```sh
rspot analyze <def> <dir> [--format text|json|sarif|html|github] [--group-by file|diagnostic]
  [--select <list>] [--ignore <list>] [--severity info|warn|error]
  [--baseline <file> | --write-baseline <file>] [--fix] [--show-snippets] [--show-suppressed]
  [--no-cache] [-n|--no-color]
```

`<def>` is the entry `.rspot` file. `<dir>` is the analysis root. Source globs and report paths are relative to that
root. Directory traversal skips symlinked files and directories and excludes `.spot-cache` at the analysis root.
When analyzing 16 or more files, per-file work runs in parallel across available CPU threads while keeping diagnostic
order deterministic. Inline `spot:ignore` comments suppress matching findings across all rule types; when any finding
is suppressed, the text summary appends `(N suppressed)`. See
[inline suppressions](language.md#inline-suppressions-spot-ignore) for syntax details.

Use `--write-baseline <file>` on an existing codebase to snapshot current findings as a deterministic JSON file keyed
by `(path, ruleId, fingerprint)` and occurrence `count`, and exit `0`. Pass `--baseline <file>` in CI to suppress those
accepted findings and fail only on new errors. Fingerprints are independent of line numbers, and text summaries append
`(N baselined)` when findings are skipped. `--baseline` and `--write-baseline` cannot be combined.

Filters (`--select`, `--ignore`, `--severity`) run before inline suppression counting, baseline writing/filtering,
and exit-code calculation. See [rule tags](language.md#rule-tags) for declaration syntax.

| Option | Default | Behavior |
| --- | --- | --- |
| `--format` | `text` | Text findings, versioned JSON, SARIF 2.1.0, offline HTML dashboard, or GitHub annotations. |
| `-g`, `--group-by` | `diagnostic` | Organize text findings by diagnostic or file. |
| `--select` | All | Comma-separated rule IDs or tags to include (`tag:<name>` matches tags only). |
| `--ignore` | None | Comma-separated rule IDs or tags to exclude (overrides `--select`). |
| `--severity` | `info` | Minimum severity to report: `info`, `warn` (or `warning`), or `error`. |
| `--show-snippets` | Off | Show source in text reports; embed snippets in SARIF and HTML. JSON is unchanged. |
| `--show-suppressed` | Off | List findings suppressed by inline `spot:ignore` comments and reasons in text output. |
| `--baseline` | Off | Ignore findings recorded in a baseline JSON file (fails only on new errors). |
| `--write-baseline` | Off | Write current findings to a baseline JSON file and exit `0`. |
| `--fix` | Off | Apply declared rule fixes (10-pass cap, cycle rollback; not with `--write-baseline`). |
| `--no-cache` | Off | Bypass per-file cache reads and writes. |
| `-n`, `--no-color` | Automatic | Disable terminal escape colors. |
| `-h`, `--help` | — | Show command usage. |

Text snippets underline every affected line of a multiline match; tabs expand to four-column stops.
For SARIF and HTML, `--show-snippets` embeds the exact match and one surrounding line on each side when available.
The dashboard numbers the source lines and highlights the matched span in expanded findings. Grouping through the
CLI affects text output only. JSON, SARIF, HTML, and GitHub output contain no terminal banner or color. GitHub
output emits workflow command annotations (`::error`, `::warning`, `::notice`) with `file`, `line`, `endLine`, and
`title` (prefixed relative to `GITHUB_WORKSPACE` when applicable; columns omitted), followed by a plain summary line.
See [annotate GitHub pull requests](ci.md#annotate-github-pull-requests) for workflow setup and Docker path notes.

```sh
rspot analyze rules.rspot src --show-snippets --group-by diagnostic
rspot analyze rules.rspot src --format json > findings.json
rspot analyze rules.rspot src --format sarif --show-snippets --no-cache > findings.sarif
rspot analyze rules.rspot src --format html --show-snippets --no-cache > findings.html
rspot analyze rules.rspot src --format github --no-cache
```

Open `findings.html` directly in your browser. The [HTML dashboard guide](ci.md#explore-an-html-dashboard) explains
filters, grouping by diagnostic or file, local SARIF imports, merging, and saving the combined dashboard.
The dashboard's **Group by** control defaults to **None** and is independent of the CLI's text-only `--group-by`.
Error findings still cause exit `1`,
even though the report is written successfully.

## Run inline tests

```sh
rspot test <def> [-n|--no-color]
```

Runs imported and local single-source and multi-file test blocks. The result names each passing or failing test.
See [testing policies](testing.md) for expectations and fixture selection.

## Explain the execution plan

```sh
rspot plan <def> [-v|--verbose] [-n|--no-color]
```

Prints the compiled pipeline in ordered phases without scanning target files:

1. **Definition files (load order)** when imports are present.
2. **Definitions** when `define` named expressions are declared, with inline `expanded:` lines showing what each call
   expands to on the owning fact field or rule.
3. **File sets** when `files` declarations exist, showing each set's include and `excluding` globs and marking each
   referencing source with its file set name and resolved globs.
4. **Scan & extract**: each `source` block's globs, exclusions, presets, ignore directives, facts (including computed
   and cross-fact fields), and per-file rules with tags, exclusions, and `why` text.
5. **Derive & compute (topological order)** when cross-fact computed fields or `derive` rules exist, showing
   dependencies and why each step runs.
6. **Cross-file & cross-source rules** for `unique`, deferred `for each`, joins (with `unless` clauses), `group`,
   and top-level `for each` queries.

| Option | Default | Behavior |
| --- | --- | --- |
| `-v`, `--verbose` | Off | Include lowered internal IR counts (tokens, patterns) per source. |
| `-n`, `--no-color` | Automatic | Disable terminal escape colors. |
| `-h`, `--help` | — | Show command usage. |

## Inspect tokens

```sh
rspot tokenize <def> <file> [--show-ignored] [-n|--no-color]
```

Shows the recognized token stream and unknown spans for each source selecting that input path. Pass `--show-ignored`
to include skipped comment, string, and interpolation spans in the table and summary. It exposes lexical recognition,
relevant literal priority, and token registration. Unknown whitespace is normal; unexpected non-whitespace gaps are
worth investigating.

## Inspect matched patterns

```sh
rspot parse <def> <file> [-n|--no-color]
```

Shows matched `forbid` and `fact` pattern trees with captures, `where` pass/fail outcomes, `report <capture>` outer
spans, token pattern labels, spans, escaped text previews, and flat wildcard skipped-token counts. Balanced groups
may display as their opening delimiter token label. Use `inspect` for evaluated fact fields and cross-file traces.
See [the debugger lab](debugger.md) for a complete sequence.

## Inspect facts and cross-file traces

```sh
rspot inspect <def> <file|dir> [--fact <name>] [-n|--no-color]
```

Accepts either a single file or a directory. For a single file, it shows extracted fact records and their captured and
local computed fields (cross-fact fields are only evaluated in directory mode). For a directory, it also evaluates
cross-fact computed fields and `derive` rules, and prints `unique` buckets, `group` traces, and `join` traces.

| Option | Default | Behavior |
| --- | --- | --- |
| `--fact` | All | Filter displayed facts and derived facts by source, fact, or `Source.Fact` name. |
| `-n`, `--no-color` | Automatic | Disable terminal escape colors. |
| `-h`, `--help` | — | Show command usage. |

Passing `--fact` hides the `unique`, `group`, and `join` trace sections.

## Exit codes and errors

| Command | Exit `0` | Exit `1` |
| --- | --- | --- |
| `analyze` | Clean or warning/info-only findings (or `--write-baseline`). | Error finding, load/I/O/eval failure. |
| `test` | All expectations pass. | Failed test or definition/load failure. |
| `plan` | Definition compiled and rendered. | Definition/load error. |
| `tokenize` | Input processed. | Definition/load/read failure or no matching source block. |
| `parse`, `inspect` | Input processed. | Definition/load/read failure, no matching source block, or evaluation error. |

Running with no arguments or `--help` / `-h` exits `0`. Unknown commands and bad command arguments exit `1`. There is
no `--version` flag; the version is printed in the startup banner. Note that banner suppression for
`--format json|sarif|html|github` only takes effect when argument parsing succeeds. Color is automatically disabled when
stdout is not a terminal or `NO_COLOR` is set to a non-empty value (empty `NO_COLOR=""` is ignored). Use `--no-color`
explicitly for predictable logs.

Definition errors point to the policy source. Findings point to analyzed input. Byte spans have exclusive ends;
user-facing line/column positions are one-based. See [CI and reports](ci.md#choose-a-report-format) for JSON fields.

All CLI commands read definitions, baselines, and matching target files as strict UTF-8 (`fs::read_to_string`).
Encountering a non-UTF-8 file aborts the command with `Cannot read '<path>': ...` on stderr and exit code `1` rather
than skipping or lossily decoding it. `rspot-wasm` similarly rejects invalid UTF-8 request frames.

## Cache behavior

`analyze` caches per-file findings and facts under `<dir>/.spot-cache/`. It still discovers and reads matching files
to check content changes. Cross-file uniqueness, joins, `derive`, deferred cross-fact rules, `group`, and top-level
`for each` rules are reevaluated every run. Only the root `.spot-cache/` directory is skipped during discovery.
Entries may contain source text and extracted values. Delete the directory or pass `--no-cache` whenever a cold scan
is preferable.
