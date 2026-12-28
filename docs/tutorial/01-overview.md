# Complete Tutorial — Part 1: Overview & Setup

This tutorial walks you through **three real-world rule suites** that ship right inside this repository — no toy
snippets, and no compiler background required.

If you prefer a quick debugging walkthrough on a single 5-line file first, read
**[How to Build a Rule (CLI)](../how-to-build-a-rule.md)** and then come right back here.

## What You Will Build (and Run)

By the end of these five short guides, you will be able to write, test, debug, and run rSpot rules across completely
different file formats:

- **[Part 2: Config Files (JSON)](02-config-files.md)** (`examples/json-config-suite`) — Banned nested JSON keys and
  missing companion config files per folder.
- **[Part 3: Policies & Conventions](03-policies-and-conventions.md)** (`examples/policy-suite`) — Duplicate rules
  inside a package, invalid filenames, and unused imports.
- **[Part 4: Application Code (C#)](04-application-code.md)** (`examples/app-code-suite`) — Style checks,
  interpolated strings, missing attribute reasons, chained calls, and duplicate routes.
- **[Part 5: Testing & Running](05-testing-and-running.md)** (all suites) — Inline single-file and multi-file
  tests, the debugging workflow, exit codes, and basic CI usage.

## How rSpot Thinks (In Plain Words)

Most static analysis tools ship with a giant parser built for *one* language (like Roslyn for C# or ESLint for
JavaScript). That makes them great for general bugs, but awkward when you want a custom rule across JSON, a policy
DSL, and C# in the same repo.

rSpot takes a simpler approach built on four ideas:

1. **Sources** — Tell rSpot *which files* to scan (`from "**/*.json"`) and *what noise to skip*
   (`ignore comments`, `ignore strings`).
2. **Patterns** — Describe *just the shape you care about*. Everything else in the file is skipped safely, so you
   never have to describe an entire programming language just to check one rule.
3. **Facts** — Optionally give a matched shape a name (like `Route` or `Import`) and a few labeled fields so you can
   reuse it, compute yes/no flags, check duplicates, or compare it across files.
4. **Rules & Tests** — Turn a pattern or fact into an `error`, `warn`, or `info` message — and keep runnable
   `test` cases right beside it in the same `.rspot` file.

## Repository Layout

All three tutorial suites live under `examples/`:

```text
examples/
├── json-config-suite/
│   ├── rules.rspot
│   └── repo/services/...          (8 JSON files across 5 service folders)
├── policy-suite/
│   ├── rules.rspot
│   └── repo/policies/...          (6 .policy files across 4 packages)
└── app-code-suite/
    ├── rules.rspot
    └── repo/src/...               (6 .cs files across 6 folders, incl. Tests & Generated)
```

## Build Once (Optional)

All commands in this tutorial run from the `app/` directory using `cargo run --`. If you prefer a shorter command,
build once in release mode and add `rspot` to your shell:

```sh
cd app
cargo build --release
alias rspot="$PWD/target/release/rspot"
```

Run `rspot --help` to confirm it works:

```text
rspot - Fast, declarative, multi-language static analysis.

Usage: rspot <COMMAND>

Commands:
  analyze   Analyze files matching a definition in a directory.
  test      Run inline tests declared in a definition file.
  tokenize  Inspect tokens and unknown spans for a single file.
  parse     Inspect matched pattern trees and skipped counts for a file.
  inspect   Dump extracted facts, fields, and spans for a single file.
```

Ready? Continue to **[Part 2: Checking Config Files (JSON)](02-config-files.md)**.
