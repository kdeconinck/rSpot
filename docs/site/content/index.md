::: hero eyebrow="v1.8.0 · Declarative Static Analysis Engine"
# Your codebase. Your conventions.

Write readable `.rspot` policies for C#, JSON, Python, Rego, Terraform, or your own internal DSL. Inspect what the
engine sees, test every rule beside its code, apply safe auto-fixes, and enforce contracts across an entire repo.

**[Start the full tutorial →](tutorial-01-foundation.md)**
**[Open playground ↗](playground/)**
**[Install CLI](installation.md)**
---
```rspot title="policies/clock.rspot" playground="csharp_duplicate_routes"
source Code from "**/*.cs" {
  preset csharp

  warn USE_UTC
    forbid "DateTime" "." prop:ident
    where prop == "Now"
    report prop
    message "Use DateTime.UtcNow instead of '{prop}'."
    why "Keep timestamps independent of local time."
    fix "UtcNow"
    tags "reliability", "ci"
}

test "Replaces local time with UTC." on Code """
  var ts = DateTime.Now;
""" expect USE_UTC at 1 fix """
  var ts = DateTime.UtcNow;
"""
```
:::

![rSpot — One engine. Any language. Declarative static analysis.](../assets/banner.webp)

## Why teams reach for rSpot

Most teams either rely on fragile regexes that drown in comments and false positives, or build and maintain heavy
compiler plugins per language. rSpot sits squarely in the sweet spot: **one fast Rust engine** with lexical
awareness, balanced structural matching, cross-file graph joins, safe auto-fixes, and inline regression tests.

::: cards cols=3
::: card icon="target" title="Zero compiler required"
Model only the syntax your rule cares about. Skip comments, strings, and interpolation noise while keeping balanced
`()`, `{}`, and `[]` boundaries intact.
:::
::: card icon="wrench" title="Safe, indent-aware fixes"
Attach `fix` clauses to `forbid` rules — replace, insert before/after, or delete — with cycle-safe rollback,
`line_indent`, `next_indent`, and `rspot analyze --fix`.
:::
::: card icon="layers" title="Cross-file graphs"
Extract structured facts, join across languages, aggregate with `count` and `sum`, expand placeholders with
`resolve`, and find cycles with `transitive` reachability.
:::
::: card icon="flask" title="Inline tests beside rules"
Prove every positive, negative, multi-file, repository-level, and auto-fix case directly inside your `.rspot` files
and run them in milliseconds with `rspot test`.
:::
::: card icon="globe" title="Offline WASM playground"
Explore **20 guided workspaces** (ShipGuard Tutorial, Debugger Lab, and Learn by scenario) plus focused deep
links, inspect every stage in your browser, and export a ZIP straight to the CLI. No backend, no uploads.
:::
::: card icon="shield" title="Built for real CI rollouts"
Emit `text`, `json`, `sarif` 2.1.0, offline `html` dashboards, or `github` PR annotations. Roll out safely with
`spot:ignore`, rule `tags`, and content-fingerprinted baselines.
:::
:::

## One transparent pipeline

Every `.rspot` policy lowers into a clear, inspectable pipeline. Whenever a rule surprises you, you never have to
guess — a dedicated CLI command and playground tab expose each stage verbatim.

::: pipeline
- Select | Globs & `files` sets | `from`, `excluding`
- Lex | Presets, `ignore`, tokens | `rspot tokenize`
- Match | Patterns & lookarounds | `rspot parse`
- Extract | Facts & computed fields | `rspot inspect`
- Derive | Joins, `transitive`, `union` | `rspot plan`
- Enforce | `forbid`, `unique`, `group` | `rspot analyze`
- Fix | Safe edits & `--fix` | `rspot test`
:::

::: spotlight eyebrow="Flagship Walkthrough · 11 Chapters" cta="Begin Part 1 →" href="tutorial-01-foundation.md"
## Build **ShipGuard**: the complete rSpot master tutorial

Instead of memorizing disconnected syntax tables, walk through one cohesive engineering story from start to finish.
**Acme Cloud** operates *OrderFlow* — a polyglot platform with C# services, JSON configs, a custom `.flow` DSL,
OPA Rego policies, Terraform permissions, and Python scripts. Over eleven hands-on chapters, you will build
**ShipGuard**, a production-grade policy suite that exercises **every single feature** of rSpot v1.8.0 —
including a 3-part ordering & indentation auto-fix capstone.
:::

::: cards cols=4
::: card icon="puzzle" badge="Part 1" href="tutorial-01-foundation.md" title="Suites & sources"
`import`, `files`, `source`, `excluding`, `define`, and `rspot plan`.
:::
::: card icon="code" badge="Part 2" href="tutorial-02-lexical-surface.md" title="Lexical surface"
Presets, `ignore`, `doc_comment`, interpolations, all 8 built-ins, and custom `token`.
:::
::: card icon="wrench" badge="Part 3" href="tutorial-03-patterns-and-fixes.md" title="Patterns & fixes"
Lookarounds, shared `pattern`, nested `match`, `report`, and all 5 `fix` forms.
:::
::: card icon="bolt" badge="Part 4" href="tutorial-04-expressions-and-helpers.md" title="Expressions & helpers"
Operators, `format`, quantifiers, `has_comment`, and all 16 string methods.
:::
::: card icon="layers" badge="Part 5" href="tutorial-05-facts-and-joins.md" title="Facts & joins"
`fact`, `per file`, metadata, `unique`, joins, positional relations, and `unless`.
:::
::: card icon="git" badge="Part 6" href="tutorial-06-graphs-and-aggregation.md" title="Graphs & totals"
`group`, `sum`, `exists`, `lookup`, `resolve`, `derive`, `left join`, `transitive`, `union`.
:::
::: card icon="flask" badge="Part 7" href="tutorial-07-testing-and-debugging.md" title="Testing & debug"
Single/multi-file/repo/fix tests, 5 debugger stages, and the playground.
:::
::: card icon="shield" badge="Part 8" href="tutorial-08-ci-and-governance.md" title="Governance & CI"
`spot:ignore`, `tags`, baselines, 5 report formats, GitHub Actions, and WASM.
:::
::: card icon="code" badge="Part 9" href="tutorial-09-ordering-detection.md" title="Ordering detection"
Decompose `using` placement, grouping, sorting, and spacing into six rules.
:::
::: card icon="wrench" badge="Part 10" href="tutorial-10-ordering-fixes.md" title="Swaps, before & after"
Multi-pass swaps, `line_indent`, `fix before`, and `fix after` spacing.
:::
::: card icon="bolt" badge="Part 11" href="tutorial-11-grouping-and-indent.md" title="next_indent & .indent()"
Cross-block indentation rewrites plus 8 multi-pass inline fix tests.
:::
:::

## Choose your starting point

::: cards cols=3
::: card icon="play" badge="0 install" href="playground-guide.md" title="Try it in the browser"
Open the WebAssembly playground with ShipGuard, Debugger Lab, and scenario labs ready to run.
:::
::: card icon="rocket" badge="5 min" href="first-policy.md" title="Write your first policy"
Create a tiny `NO_FIXME` check, prove it with two inline tests, and enforce it via CLI.
:::
::: card icon="terminal" badge="Hands-on" href="debugger.md" title="The debugger lab"
Walk through tokens, balanced groups, facts, and duplicates step by step with downloads.
:::
::: card icon="code" badge="C#" href="application-code.md" title="Policies for C#"
Enforce `DateTime.UtcNow` and chained Minimal API route rules with the `csharp` preset.
:::
::: card icon="book" badge="Lookup" href="language.md" title="Policy language reference"
Every keyword, operator, precedence rule, helper method, metadata field, and boundary.
:::
::: card icon="compass" badge="CLI" href="cli.md" title="CLI & report reference"
All six commands, flags, exit codes, caching, parallelism, and strict UTF-8 behavior.
:::
:::

## Commercial use and license

rSpot is free for non-commercial use under **`LicenseRef-PolyForm-Noncommercial-1.0.0`**. Commercial teams receive
a **free 30-day evaluation** with no sign-up required; continued commercial use is **€10/developer/month** (billed
annually at €120/dev/year), counted by unique human committers in the last 30 days on analyzed repositories.

Read [commercial use and support](commercial.md) for full terms, monorepo guidance, and contact details, or email
[Kevin De Coninck](mailto:kevin.dconinck@gmail.com?subject=rSpot%20commercial%20license).
