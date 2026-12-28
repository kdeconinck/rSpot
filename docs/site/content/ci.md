# Run rSpot in CI

Run policy tests before scanning a repository, choose an intentional severity threshold, and save a machine-readable
report for the tools that consume it.

## Start with the process contract

```sh
rspot test policies/rules.rspot
rspot analyze policies/rules.rspot . --format json --no-cache > findings.json
```

`test` exits `1` if an expectation fails or the suite cannot load. `analyze` exits `1` for any error finding or a
load, I/O, or evaluation failure. Warning-only and info-only results exit `0`. There is currently no CLI severity
threshold flag: use `error` in the policy for checks that must fail the build.

Machine-readable modes emit only a report to stdout; definition and runtime failures go to stderr. A failing command
may therefore leave an empty or incomplete report file. Check the process status as well as the report.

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
| `text` | Local development | Grouping, colors, optional source snippets and explanations. |
| `json` | Scripts and custom dashboards | Versioned schema with a diagnostic array and summary counts. |
| `sarif` | Tools accepting SARIF | SARIF 2.1.0, encoded relative artifact URIs, and standard severity levels. |

```sh
rspot analyze policies/rules.rspot . --format sarif --no-cache > findings.sarif
rspot analyze policies/rules.rspot . --group-by diagnostic --show-snippets
```

JSON has `version: 1`, `diagnostics`, and `summary`. Diagnostics contain `ruleId`, `severity`, `path`, `span`,
`startLine`, `startColumn`, `endLine`, `endColumn`, `message`, and nullable `why`. Spans are zero-based UTF-8 byte
ranges with exclusive ends. Lines and columns are one-based; columns count Unicode characters. SARIF uses the same
positions and maps `info` to `note`. Text grouping and snippet flags do not change JSON or SARIF.

## Make caching an explicit choice

By default, the CLI stores per-file diagnostics and facts in the analyzed directory's `.spot-cache/`. Entries are
keyed by definitions, source plans, relative paths, and content. Uniqueness and joins run on every invocation.
Corrupt or unreadable cache entries trigger fresh analysis.

Use `--no-cache` for a disposable CI scan. If you reuse the cache, remember that entries contain source text and
extracted values. Every invocation still discovers and reads matching files to check for changes; cached execution
is not an incremental file-watcher service.

Use release builds for timing comparisons. File discovery can dominate a small policy, so a warm cache does not
necessarily produce a large speedup. Avoid claiming performance from debug builds or a single fixture run.
