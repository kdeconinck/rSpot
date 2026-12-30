# Part 1: Suites, File Sets & Sources

In this eight-part tutorial, you will build **ShipGuard** — a complete, production-grade rSpot policy suite for
**Acme Cloud's** polyglot platform, *OrderFlow*. Every single chapter builds on the last, and together they cover
**100% of rSpot v1.7.0**.

::: playground Follow Part 1 live in the Playground
Start from scratch with **[ShipGuard · Starting point ↗](playground/?example=shipguard_start)** (full *OrderFlow*
repo loaded), or jump straight to the completed checkpoint:
**[ShipGuard · Part 1 ↗](playground/?example=shipguard_part_1)**.
:::

::: note What you are protecting
*OrderFlow* is a realistic monorepo with six different text formats: C# ASP.NET APIs, `appsettings.json` configs,
a custom internal `.flow` routing DSL, OPA Rego authorization policies, Terraform permissions, and Python deploy
scripts — plus repository files like `LICENSE` and `README.md`.
:::

## Meet the repository

Here is the layout of *OrderFlow* alongside the modular policy suite we will assemble:

```text
orderflow/
├── LICENSE
├── policies/
│   ├── rules.rspot          # Entry point: imports + top-level graphs & joins
│   ├── shared.rspot         # Reusable file sets, define helpers, shared patterns
│   ├── csharp.rspot         # C# APIs, doc comments, auto-fixes
│   ├── config.rspot         # appsettings.json & companion checks
│   ├── flow.rspot           # Custom .flow DSL, weights, placeholders, deps
│   ├── security.rspot       # Rego, Terraform, and Python rules
│   └── compliance.rspot     # LICENSE presence, README per service
├── infra/
│   └── permissions.tf
├── ops/
│   └── deploy.py
├── rego/
│   └── authz/
│       └── orders_policy.rego
└── services/
    └── orders/
        ├── README.md
        ├── OrdersController.cs
        ├── appsettings.json
        ├── appsettings.Development.json
        └── routes.flow
```

You do not need a C# compiler, a Rego CLI, a Terraform runner, or a custom DSL parser. **One** `rspot` command
analyzes the entire tree in milliseconds.

## Compose a suite with `import`

Rather than dumping every rule into a single file, split ShipGuard into focused modules with a single entry point,
`policies/rules.rspot`:

```rspot
import "shared.rspot"
import "csharp.rspot"
import "config.rspot"
import "flow.rspot"
import "security.rspot"
import "compliance.rspot";
```

An optional semicolon may follow each `import`. Keep these loading guarantees in mind:

- **Relative paths:** Imports resolve relative to the file containing the `import`, never the working directory.
- **Depth-first, once each:** Each canonical file loads once in import order before local declarations. Even if
  both `csharp.rspot` and `flow.rspot` import `shared.rspot`, rules and tests are never duplicated.
- **Order-independent linking:** Top-level `files`, `define`, shared `pattern`, `derive`, `group`, and join rules
  compile after every file finishes loading.
- **Glob independence:** `source` globs always resolve relative to the `<dir>` passed to `rspot analyze`, no matter
  where the `.rspot` files live.
- **Exact error locations:** Missing imports and cycles point to the import string; syntax errors point to the
  originating file. Changing any imported file automatically invalidates `.spot-cache/`.

::: tip Split tests into their own imported file
A file can contain **only** imports, **only** `files`, **only** `define`, or **only** shared `pattern`
declarations. To place tests in a separate file, add its `import` statements at the top first — importing a suite
runs every reachable inline test together under `rspot test`.
:::

## Reuse glob lists with `files`

*OrderFlow* has generated code, build outputs, and test projects that should stay out of production C# rules.
Declare a reusable file set in `policies/shared.rspot` instead of repeating those exclusions on every `source`:

```rspot
files ProductionCSharp = "**/*.cs"
  excluding "**/*Tests/**", "**/*.Tests.*/**", "**/obj/**", "**/bin/**"
```

A `source` references a named file set directly and can append its own extra exclusions:

```rspot
files ProductionCode = "**/*.cs" excluding "**/obj/**", "**/bin/**"

source ApiCode from ProductionCode excluding "**/Generated/**" {
  warn NO_TODO
    forbid "TODO"
    message "Resolve TODO in production API code."
}

test "Skips generated files." {
  file "services/orders/Generated/Client.cs" = """
    // TODO: generated
  """;
  expect none
}
```

Glob syntax normalizes path separators to `/` and supports:

| Wildcard | Matches | Example |
| --- | --- | --- |
| `**` | Zero or more directories | `**/Generated/**` |
| `*` | Any characters in one path segment | `*Tests` |
| `?` | Exactly one character | `v?.cs` |

::: warning Remember the two `excluding` placements
- **Source-level** `excluding` goes right after `from <globs|file_set>` and before `{`.
- **Rule-level** `excluding` goes **after** `forbid` (or `unique` / `for each`), **before** `message`.
- Symlinked files and directories are always skipped during directory walks.
- A `source` accepts either one named file set **or** comma-separated literal globs — never both in the same `from`.
:::

## Share helper logic with `define`

Several ShipGuard rules normalize service folder names into lowercase snake-case identifiers. Put a top-level
`define` in `policies/shared.rspot` so every rule computes the exact same key:

```rspot
define component_key(dir) = dir.last("/").lower().replace(".", "_")
define is_prod_env(env) = env in ("prod", "production")
define strip_slashes(text) = text.trim().replace("\\", "/")

source Services from "**/*.flow" {
  fact ServiceMarker per file {
    component = component_key(file.dir)
  }

  warn PROD_DEBUG
    forbid "debug" "=" env:str
    where is_prod_env(env.unquote())
    message "Debug mode must not be enabled in '{env.unquote()}'."
}

test "Flags debug mode in production." on Services """
  debug = "prod"
""" expect PROD_DEBUG at 1

test "Allows debug mode in staging." on Services """
  debug = "staging"
""" expect none
```

Keep these `define` rules in mind:

- Bodies may use only parameters, literals, operators, string helpers, and other `define` calls — not fact fields,
  captures, `format(...)`, cross-fact queries, or scoped pattern operators.
- Calls work in computed fields, `where` clauses, and `unless` conditions (not inside `message` / `why` templates).
- Calls expand before evaluation, so `rspot plan` prints every definition and each call's expanded form.
- Collisions with built-in functions (`count`, `sum`, `lookup`, `format`, `resolve`, `item`, `item_count`,
  `has_comment`), reserved words (`exists`, `all`, `any`, `none`, `in`, `not`, `true`, `false`), wrong arity, and
  direct/indirect recursion all fail loudly at compile time.

::: note Contextual keywords stay usable
`define`, `files`, and `per` remain valid as capture, field, and fact names whenever they are not used in a
declaration position. Definition names also stay usable unless followed by `(`.
:::

## Verify the suite with `rspot plan`

Before scanning a single input file, ask rSpot to explain the compiled pipeline:

```sh
rspot plan policies/rules.rspot
rspot plan --verbose policies/rules.rspot
```

`rspot plan` prints ordered phases:

1. **Definition files (load order)** — every file pulled in by `import`.
2. **Definitions** — every `define` helper plus inline `expanded:` lines where it is called.
3. **File sets** — every `files` declaration plus resolved globs on each referencing source.
4. **Scan & extract** — each `source`, its globs, exclusions, presets, ignores, facts, and local rules.
5. **Derive & compute** — topologically sorted cross-fact fields and `derive` steps.
6. **Cross-file & cross-source rules** — `unique`, deferred `for each`, joins, `group`, and top-level `for each`.

Pass `-v` / `--verbose` to include lowered internal token and pattern IR counts per source.

::: playground Try Part 1 concepts live
Explore modular imports in [`modular`](playground/?example=modular), reusable glob sets in
[`file_sets`](playground/?example=file_sets), exclusions in
[`exclude_generated`](playground/?example=exclude_generated),
and named expressions in [`named_expressions`](playground/?example=named_expressions).
:::

::: checkpoint Ready for Part 2
You now know how to organize a multi-file `.rspot` suite, reuse glob exclusions with `files`, share expression
helpers with `define`, and inspect the compiled plan before touching a single source file. Next, we teach ShipGuard
how to read every language's comments, strings, interpolations, and tokens.
:::
