# Run rSpot in CI

Run policy tests before scanning a repository, choose an intentional severity threshold, and save a machine-readable
report for the tools that consume it.

## Start with the process contract

```sh
rspot test policies/rules.rspot
rspot analyze policies/rules.rspot . --format json --no-cache > findings.json
```

`test` exits `1` if an expectation fails or the suite cannot load. `analyze` exits `1` for any error finding or a
load, I/O, or evaluation failure. Warning-only and info-only results exit `0`. Use `--severity info|warn|error`,
`--select`, and `--ignore` to filter reported findings, and `--baseline` / `--write-baseline` for gradual adoption.

Machine-readable modes emit only a report to stdout; definition and runtime failures go to stderr. On error findings,
the complete report is written before exiting `1`; a load, I/O, or evaluation failure may leave an empty report file.
Check the process status as well as the report.

## A minimal GitHub Actions job

This example assumes the rSpot source lives under `tools/rSpot` in your repository. Pin that checkout to a reviewed
revision through your repository's own source management. It also assumes a Rust toolchain is installed on the runner.

```yaml
name: Repository policies
on: [push, pull_request]
jobs:
  policy:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v6
      - name: Build rSpot
        run: cargo build --release -p rspot-cli --manifest-path tools/rSpot/app/Cargo.toml
      - name: Verify the rules
        run: tools/rSpot/app/target/release/rspot test policies/rules.rspot
      - name: Analyze the repository
        run: >-
          tools/rSpot/app/target/release/rspot analyze
          policies/rules.rspot . --format json --no-cache > findings.json
```

Adjust the binary path when using `CARGO_TARGET_DIR`. Configure your CI's artifact step to run even after a finding
fails the analysis step if you want to retain the report. Uploading an artifact and importing findings into a code
scanning UI are separate integrations; generating SARIF alone does not publish it anywhere.

## Choose a report format

| Format | Best for | Details |
| --- | --- | --- |
| `text` | Terminal use | Grouping, colors, optional source snippets, explanations, and suppressed list. |
| `json` | Scripts and custom dashboards | Versioned schema with a diagnostic array and summary counts. |
| `sarif` | Tools accepting SARIF | SARIF 2.1.0, encoded relative artifact URIs, and standard severity levels. |
| `html` | Exploring and sharing findings | A single offline dashboard with local SARIF import and merging. |
| `github` | GitHub Actions pull requests | Workflow annotations (`::error`, `::warning`, `::notice`) + summary. |

```sh
rspot analyze policies/rules.rspot . --format sarif --no-cache > findings.sarif
rspot analyze policies/rules.rspot . --format github --no-cache
rspot analyze policies/rules.rspot . --group-by diagnostic --show-snippets
```

JSON has `version: 1`, `diagnostics`, and `summary` (`files`, `errors`, `warnings`, `info`). Diagnostics contain
`ruleId`, `severity`, `path`, `span` (`start`, `end`), `startLine`, `startColumn`, `endLine`, `endColumn`, `message`,
and nullable `why`. When running without `--fix`, diagnostics with a rule `fix` also include `fix` (`span` and
`replacement`) in JSON and a standard SARIF 2.1.0 `fixes` array. Unlocated repository-level findings (`require any`) set
all location fields to `null` in JSON,
omit `locations` in SARIF, omit `file`/`line`/`endLine` in GitHub output, and appear under `Repository` in text and
HTML reports. Spans are zero-based UTF-8 byte ranges with exclusive ends. Lines and columns are one-based;
columns count Unicode characters. SARIF 2.1.0 (`$schema`, `version: "2.1.0"`, `tool.driver.{name,version}`,
`columnKind: "unicodeCodePoints"`) uses the same positions, maps `info` to `note`, percent-encodes artifact URIs, and
puts non-null explanations in `properties.why`. Text grouping affects text output only. `--show-snippets` does not
change JSON, but adds `region.snippet.text` and (when it includes surrounding lines) `contextRegion` with one line
on each side to SARIF.

## Annotate GitHub pull requests

Use `--format github` to emit GitHub Actions workflow commands directly to stdout. No extra upload step or
`security-events` permission is required — GitHub turns each line into an inline annotation on pull request diffs:

```yaml
- name: Analyze the repository
  run: >-
    rspot analyze policies/rules.rspot src
    --format github --no-cache
```

Each finding produces one line, followed by the plain summary line:

```text
::warning file=src/api.cs,line=12,endLine=12,title=NO_TODO::Remove TODO.%0AUse a tracked issue.
::error file=src/auth.cs,line=4,endLine=6,title=NO_EVAL::Avoid eval.
Analyzed 12 file(s): 1 error(s), 1 warning(s), 0 info - Analysis took 0.012 seconds.
```

How output maps to GitHub Actions:

- Severities map `error` → `::error`, `warn` → `::warning`, and `info` → `::notice`.
- `title` holds the rule ID; any `why` explanation is appended after the message (`%0A`).
- File paths are automatically prefixed relative to `GITHUB_WORKSPACE` when `<dir>` is a subdirectory of the
  checkout (so analyzing `src` emits `src/...`). If you run inside Docker with a different mount path (such as
  `/work`), unset or pass `GITHUB_WORKSPACE=/work` only when the mount matches your repository root, or analyze `.`
  so paths remain repository-relative.
- `col` and `endColumn` are omitted because GitHub's workflow command docs do not specify whether `endColumn` is
  inclusive or exclusive.
- No startup banner or ANSI escape codes are emitted, and `analyze` still exits `1` after printing all annotations
  when any `error` finding remains.
- Combine with `--baseline`, `--severity`, `--select`, or `--ignore` to annotate only relevant or new findings.

When there are no findings, only the summary line is printed and the step exits `0`. If you want persistent alerts
in GitHub Code Scanning instead of workflow annotations, export `--format sarif` and upload the file with your
code-scanning action.

## Explore an HTML dashboard

Generate a dashboard and open the file in your browser:

```sh
rspot analyze policies/rules.rspot . --format html --show-snippets --no-cache > findings.html
```

The file includes its styles, scripts, and findings. It works offline, including when opened directly from disk,
and follows the documentation and playground's light/dark appearance. Error findings still produce the report
and exit `1`; configure your CI artifact upload to run after failed analysis if you want to retain it.

Use the search field and severity/tool filters to explore findings. **Group by** defaults to **None**; choose
**Diagnostic** to collect findings by tool and rule ID, or **File** to group by their primary file path. Unlocated
rSpot findings appear under **Repository**; external SARIF results without a file appear under
**No physical location**. Group headings count filtered findings across all pages;
large groups continue on the next page. Resetting filters preserves the selected grouping.

Expand a finding to read its full message, rule explanation, physical locations, and source report names.
With `--show-snippets`, numbered source previews highlight the match and include one line of surrounding context
on each side when available. Previews work offline because the source is embedded; reports without snippets
continue showing locations. Totals describe the full collection; filters only
change the visible results. Affected files counts distinct reported paths, rather than all scanned files.

Choose **Import SARIF** to select one or more local SARIF 2.1.0 files, including reports from other tools. All runs
are merged with the current collection. Rule indices, artifact indices, and direct URI bases are resolved;
project-level results without physical locations are retained. Plain-text messages are preferred, and Markdown
messages are shown as literal text. Imported `contextRegion.snippet.text` is preferred over `region.snippet.text`.
The dashboard uses each run's column convention to highlight matches, including Unicode characters and multiline
regions. Importing a report with snippets enriches matching findings without counting them again. Findings whose
SARIF result includes `fixes` display a read-only `fix available` pill next to the rule ID; running
`rspot analyze --fix` omits `fixes` so the pill is hidden. The dashboard does not apply fixes or render code flows,
and does not fetch source files when snippets are missing.

Matching tool names, rule IDs, severity, messages, explanations, and physical locations identify duplicates.
Duplicates retain their report names and count once. Paths are not rebased across different checkout roots,
so reports should use consistent paths to combine matching locations. Invalid import batches leave the existing
collection unchanged. Imports stay in memory; no files are uploaded or modified.

Choose **Save dashboard** to download a single HTML file containing the full merged collection, including findings
hidden by filters. Reopen that file later to continue exploring or importing. Reloading the original dashboard
discards unsaved imports. Saved reports also retain embedded source snippets.

## Make caching an explicit choice

By default, the CLI stores per-file diagnostics and facts in the analyzed directory's `.spot-cache/`. Entries are
keyed by cache format, CLI version, loaded definition paths and contents, source plan index, relative paths, and file
contents. Uniqueness, joins, `derive`, deferred cross-fact rules, `group`, and top-level `for each` rules run on
every invocation. Only the root `.spot-cache/` directory is skipped during discovery. Corrupt or unreadable cache
entries trigger fresh analysis.

Use `--no-cache` for a disposable CI scan. If you reuse the cache, remember that entries contain source text and
extracted values. Every invocation still discovers and reads matching files to check for changes; cached execution
is not an incremental file-watcher service.

Use release builds for timing comparisons. File discovery can dominate a small policy, so a warm cache does not
necessarily produce a large speedup. Avoid claiming performance from debug builds or a single fixture run.
