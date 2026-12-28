# rSpot

**Any language. Your rules.**

rSpot is a fast, dependency-light static analysis tool written in Rust. You describe what to look for — in any text
format, configuration file, policy language, or source language — inside plain `.rspot` rule files, then check your
repository from the command line.

Traditional linters ask *"does this code follow general best practices?"* rSpot answers *"does this repository follow
the conventions, guardrails, and cross-file contracts our team agreed on?"*

For example, you can check whether:

- Every service folder has both `appsettings.json` and `appsettings.Development.json`.
- A dangerous key never appears inside a `"Security"` JSON section — even nested several levels deep.
- Policy files follow naming conventions, never duplicate rule names within a package, and never leave unused imports.
- Every API endpoint calls `.WithTags(...)` and `.RequireAuthorization(...)` (or `.AllowAnonymous()`), and no two
  modules register the same route twice.

> **Status:** rSpot is in active development. Core analysis, facts, cross-file joins, built-in tests, and debugging
> commands, caching, parallel scans, JSON/SARIF reports, file imports, and the offline browser playground work today.
> Upcoming distribution work is tracked in [ROADMAP.md](ROADMAP.md) — see
> [What's Supported](docs/supported-features.md) for the exact current feature list.

## Quick Start

You need Rust (Cargo) installed. All commands below run from the `app/` directory:

```sh
cd app

# Run the inline tests inside the starter example.
cargo run -- test ../examples/no-todo/rules.rspot

# Analyze the sample folder.
cargo run -- analyze ../examples/no-todo/rules.rspot ../examples/no-todo/sample
```

You should see all 3 tests pass, followed by aligned findings for `TODO` and `FIXME`:

```text
[Warn]:  nested/checklist.txt@3:3 - Remove 'TODO' before shipping.
[Warn]:  notes.txt@2:3            - Remove 'TODO' before shipping.
[Error]: notes.txt@4:1            - Resolve 'FIXME' before merging.

Analyzed 3 file(s): 1 error(s), 2 warning(s), 0 info - Analysis took 0.001 seconds.
```

`rspot analyze` exits with code `1` when any **error** finding is reported (like `NO_FIXME` above), and `0` when
only warnings or info messages appear (or when everything is clean).

To build a reusable binary without `cargo run`:

```sh
cd app
cargo build --release
./target/release/rspot --help
```

## A Taste of `.rspot`

A rule file groups checks by **source** (which files to scan). Here is a small example that catches duplicate
routes and missing tags across files:

```rspot
source api from "**/*.api" {
  ignore comments "//"

  fact Route match verb:ident path:str chain:("." ident "(" str ")")* {
    has_tag = chain contains ".WithTags("
  }

  warn ROUTE_MISSING_TAG
    for each r in Route
    where !r.has_tag
    message "Route '{r.verb} {r.path.unquote()}' is missing '.WithTags(...)'."
    why "Every endpoint must belong to a documentation tag."

  error DUPLICATE_ROUTE
    unique Route by (verb, path)
    message "Route '{verb} {path.unquote()}' is registered more than once."
}
```

## What You Can Do Today

- **Pick exact files** with `from` and `excluding` globs (`**`, `*`, `?`), plus per-rule `excluding` filters.
- **Skip noise safely** with `ignore comments` and `ignore strings`, including `except` rules for interpolated
  strings like `$"...{expr}"` and `` `...${expr}` ``.
- **Match patterns cleanly** using inline words/symbols, built-in types (`ident`, `int`, `str`, `newline`), custom
  character classes (`token`), balanced delimiters (`parens`, `braces`, `brackets`), flat `...` skips, alternation
  (`|`), quantifiers (`?`, `*`, `+`), and reusable `pattern` declarations.
- **Filter with readable conditions** using `where` (`==`, `!=`, `<`, `<=`, `>`, `>=`, `!`, `&&`, `||`), string
  helpers (`.unquote()`, `.trim()`, `.lower()`, `.startsWith()`, `.endsWith()`), and scoped `contains` /
  `does not contain`.
- **Extract facts & check across files** with `fact` declarations, computed fields, implicit `file.*` metadata,
  `for each` rules, `unique ... by (...)` checks, and cross-file / cross-source `require` / `forbid matching` joins.
- **Test right next to your rules** with single-file and multi-file inline `test` blocks.
- **Debug step by step** with `tokenize`, `parse`, and `inspect` before enforcing a single rule.

## CLI Commands

| Command | Purpose |
| --- | --- |
| `rspot analyze <def> <dir>` | Scan matching files in `<dir>` and report findings. |
| `rspot test <def>` | Run all inline `test` blocks inside `<def>`. |
| `rspot tokenize <def> <file>` | Show recognized tokens and unknown spans for one file. |
| `rspot parse <def> <file>` | Show matched pattern trees and skipped counts for `forbid` rules. |
| `rspot inspect <def> <file>` | Dump extracted facts, fields, computed values, and spans. |

All subcommands accept `-n, --no-color` and `-h, --help`. Color output turns off automatically when stdout is not a
terminal or when `NO_COLOR` is set.

Add `--show-snippets` to `analyze` to display numbered source lines, caret underlines, and the rule's interpolated
`why` explanation when present. Snippets are hidden by default. Multiline matches underline each affected line;
tabs expand to four-column stops.
Use `--group-by file` (default) or `--group-by diagnostic` to organize findings.

Use `analyze --format text|json|sarif` to choose a report format; `text` is the default. JSON and SARIF write only
one report to stdout, without the banner, colors, snippets, or elapsed time. Definition, I/O, and evaluation errors
go to stderr. All formats exit `1` for error findings and `0` for warning/info-only or clean results.

The JSON report has schema `version: 1`, a `diagnostics` array, and a `summary` with file and severity counts.
Each diagnostic includes `ruleId`, `severity` (`error`, `warning`, `info`), a path relative to the analyzed directory,
`span` (zero-based UTF-8 byte offsets, exclusive end), `startLine`, `startColumn`, `endLine`, `endColumn`, `message`,
and nullable `why`. Lines and columns are one-based; columns count Unicode characters and end positions are exclusive.
SARIF 2.1.0 uses the same positions, URI-encoded relative paths, levels `error`/`warning`/`note`, and optional
`properties.why` explanations. `--group-by` and `--show-snippets` affect only text reports.

```sh
rspot analyze rules.rspot src --format json > findings.json
rspot analyze rules.rspot src --format sarif > findings.sarif
```

Compose suites with top-level imports, resolved relative to the file containing each import:

```rspot
import "rules/config.rspot"
import "rules/application.rspot"
```

A file may contain only imports, or combine imports with local sources, joins, and tests. An optional `;` may follow
an import. Dependencies load depth-first in import order before local declarations; each canonical file loads once,
including shared dependencies. Source names must be unique across the suite. All sources are available to joins,
and `rspot test` runs imported and local test blocks. File globs remain relative to the analyzed directory.
Missing imports and cycles report the importing path and string location; syntax and lowering errors report the
original definition file. Imported file changes invalidate cached analysis results.

Use an optional language preset inside a source block to reuse bundled `.rspot` declarations:

```rspot
source Code from "**/*.cs" {
  preset csharp
  warn NO_TODO forbid "TODO" message "Remove TODO."
}
```

Presets expand into ordinary declarations before lowering and work with every command, including imported suites
and inline tests. They preserve the source's name, file globs, and rules; additional declarations remain additive.
Unknown or repeated preset names report the directive's location.

| Preset | Bundled declarations |
| --- | --- |
| `json` | Reusable `json_member = str ":"` pattern; strings remain visible for key and value checks. |
| `csharp` | Line/block comments, character literals, regular/verbatim strings, and interpolated expression holes. |
| `python` | `#` comments and single/triple-quoted strings. Formatted strings are skipped in full. |

These are small lexical conventions, not complete language grammars. C# raw strings and Python raw-string escape
semantics are not modeled. Copy and adapt the definitions in `app/crates/rspot-core/presets/` for other conventions.
See [`presets-demo`](examples/presets-demo/rules.rspot) for a suite with all three presets and inline tests.

`analyze` caches per-file diagnostics and facts in `<dir>/.spot-cache/`, keyed by the definition, source plan,
relative path, and file content. Cross-file uniqueness and joins are checked on every run. Use `--no-cache` to
bypass cache reads and writes. Unreadable or corrupt entries trigger fresh analysis; the cache directory can be
deleted at any time and is excluded from analysis. Cache entries contain source text and extracted values.

Caching skips per-file rule evaluation; every run still scans directories, reads matching files to check their
content, and evaluates cross-file rules. If file discovery dominates, cached and uncached runs can take nearly the
same time. Use `cargo run --release -- analyze ...` for performance comparisons.

## Documentation

The [WebAssembly browser engine](docs/browser-engine.md) exposes tokenize, parse, inspect, test, and multi-file
analyze operations for static applications, using in-memory files and no backend service.
The [offline playground](app/playground/README.md) provides rule and file editors, all operation views, and ZIP
import/export. Build it once, then open its `index.html` directly from disk.

Start with **How to Build a Rule** if you want to learn the debugging workflow fast, or walk through the **Complete
Tutorial** from start to finish:

- **[How to Build a Rule (CLI)](docs/how-to-build-a-rule.md)** — Build a rule one small clue at a time using
  `tokenize`, `parse`, `inspect`, `test`, and `analyze`.
- **Complete Tutorial** — An end-to-end, plain-language walkthrough across realistic projects:
  1. [Part 1: Overview & Setup](docs/tutorial/01-overview.md) — How rSpot thinks, the folder layout, and what you
     will build.
  2. [Part 2: Checking Config Files (JSON)](docs/tutorial/02-config-files.md) — Banned nested keys, string helpers,
     and required companion files per directory.
  3. [Part 3: Policies, Naming & Uniqueness](docs/tutorial/03-policies-and-conventions.md) — Package-scoped
     collisions, filename conventions, and unused imports.
  4. [Part 4: Application Code (C#)](docs/tutorial/04-application-code.md) — Style checks, interpolated strings,
     missing attribute reasons, chained calls, and unique routes across modules.
  5. [Part 5: Testing, Debugging & Running](docs/tutorial/05-testing-and-running.md) — Writing inline tests,
     reading exit codes, running checks in CI, and troubleshooting.
- **[What's Supported (Reference)](docs/supported-features.md)** — Complete, honest guide to every supported
  feature, syntax rule, gotcha, and what is not built yet.
- **[Examples](examples/README.md)** — Runnable `.rspot` suites and sample repositories included in this repo.
- **[Roadmap](ROADMAP.md)** — Completed phases and upcoming features.

## License

Copyright (c) 2026 Kevin De Coninck. Licensed under `LicenseRef-PolyForm-Noncommercial-1.0.0`.
See [LICENSE](LICENSE) for the full terms, including the noncommercial restriction.
