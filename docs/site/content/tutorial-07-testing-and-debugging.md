# Part 7: Testing, Debugging & Playground Workflow

A policy without tests is just a guess waiting to break during a refactor. In this chapter you will protect every
ShipGuard rule with all **four inline test forms**, walk the **5-stage debugging loop**, and move seamlessly
between the browser playground and the CLI.

::: playground Open Part 7 in the Playground
Load **[ShipGuard · Part 7 ↗](playground/?example=shipguard_part_7)** to run all 5 inline tests (single-file,
clean, multi-file, repo-level, and auto-fix) directly in the **Tests** tab.
:::

## The four inline test forms

Store tests right inside your `.rspot` files (or in dedicated imported test files). Triple-quoted `"""..."""`
snippets are **automatically dedented**, and `at <line>` is 1-based relative to the dedented content:

| Test form | Syntax | Best for |
| --- | --- | --- |
| Single-source | `test "..." on <Src> """...""" expect RULE at N` | Fast local checks |
| Clean (negative) | `test "..." on <Src> """...""" expect none` | Regression guards |
| Multi-file | `test "..." { file "a" = """..."""; expect RULE at N }` | `unique`, joins, globs |
| Repository-level | `test "..." { file "a" = """..."""; expect RULE }` | `require any` (no line!) |
| Auto-fix | `... expect RULE at N fix """..."""` | Verify fix output & convergence |

```rspot
source TestLab from "**/*.cs" {
  preset csharp

  warn USE_UTC
    forbid "DateTime" "." p:ident
    where p == "Now"
    report p
    message "Use UtcNow."
    fix "UtcNow"
}

test "Rewrites local clock call." on TestLab """
  var d = DateTime.Now;
""" expect USE_UTC at 1 fix """
  var d = DateTime.UtcNow;
"""

test "Ignores DateTime.Now in comment." on TestLab """
  // DateTime.Now
""" expect none
```

::: warning One expectation per test block
`expect RULE at <line>` asserts **exactly one** diagnostic in total across the snippet — any extra finding fails the
test. Prefer small, single-purpose tests over giant mixed snippets. `fix` cannot be combined with `expect none`.
:::

## Build a bulletproof test matrix

For each rule in ShipGuard, aim for these five tiny cases:

1. **Smallest violation** — the minimal input that must trigger `RULE`.
2. **Smallest clean case** — the canonical allowed input (`expect none`).
3. **Comment / string decoy** — confirms lexical `ignore` and interpolation boundaries.
4. **Adjacent / nested scope** — confirms balanced delimiters prevent spillover.
5. **Cross-file / glob case** — virtual paths exercising `excluding`, `unique`, joins, or `derive`.

Run the entire suite — local and imported — with:

```sh
rspot test policies/rules.rspot
```

A failed expectation or evaluation error prints the exact failing test name and exits `1`.

## The 5-stage debugging workflow

Whenever a rule surprises you, stop guessing and inspect the **earliest** stage that can explain the mismatch:

::: pipeline
- Plan | Load order, expansions, topo sort | `rspot plan`
- Tokenize | Visible, unknown & ignored spans | `rspot tokenize`
- Parse | Pattern trees, captures, `where` | `rspot parse`
- Inspect | Facts, cross-fact fields, traces | `rspot inspect`
- Test | Reproduce in minimal fixture | `rspot test`
:::

| Symptom | First command | What to look for |
| --- | --- | --- |
| Rule never fires | `rspot tokenize --show-ignored` | Does the glob match? Is text hidden in an ignored span? |
| Pattern stops early | `rspot tokenize` | First unexpected non-whitespace unknown gap. |
| Wrong lines highlighted | `rspot parse` | Outer span vs `report` capture; flat `...` spillover. |
| `for each` / `join` empty | `rspot inspect <def> <dir>` | Fact records, quotes, `--fact Source.Fact` filter. |
| Derived order looks wrong | `rspot plan --verbose` | Topological dependencies and `expanded:` helper lines. |

::: tip `rspot inspect` works on a file or a directory
Pass a single file to inspect captured and local computed fields. Pass a directory to also evaluate cross-fact
computed fields, `derive` / `transitive` / `union` sets, `unique` buckets, `group` traces, and `join` traces. Add
`--fact Source.Fact` to focus on one record type (hiding trace sections).
:::

## Work faster in the browser playground

Open the **[rSpot Playground](playground/)** for instant feedback with zero installation:

- **17 guided workspaces** (ShipGuard Tutorial, Debugger Lab, and Learn by scenario) in the header picker, plus
  deep links via `?example=<name>`.
- **Six live result tabs:** Findings, Plan, Tokens, Parse tree, Facts, and Tests — with **Visual** and **JSON**
  modes on Plan, Parse tree, and Facts.
- **Auto-run** reruns after 350 ms; press **Ctrl / Cmd + Enter** to force a run manually.
- **Multi-file workspaces:** add virtual input files and additional `.rspot` definitions imported by `rules.rspot`.
- **Round-trip with CLI:** click **Export ZIP** to download `rspot-workspace.zip`, extract it, and run:

```sh
rspot test rules.rspot
rspot analyze rules.rspot files --show-snippets
```

::: note Workspaces stay in memory
Nothing is uploaded to any server, and nothing persists across reloads. Export a ZIP before closing your tab!
:::

::: checkpoint Ready for Part 8
Every ShipGuard rule is now backed by focused tests and inspectable at every stage. In the final chapter, we roll
out ShipGuard safely to a real team using suppressions, tags, baselines, all 5 report formats, GitHub Actions, and
WebAssembly embedding!
:::
