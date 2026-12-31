# Part 1: Suites, File Sets & Sources

In this eleven-part tutorial, you will build **ShipGuard** — a real, working rSpot policy suite for **Acme Cloud's**
polyglot monorepo, *OrderFlow*. Every chapter walks you through the exact files to create, the code to add, what
each step does, and the exact findings you should see.

By the end of Part 8, you will have built the complete `ShipGuard` suite using **100% of rSpot v1.9.0** — ending
with **30 active findings**, **1 suppressed finding**, and **5 passing inline tests**. Parts 9–11 then add a
three-chapter ordering, grouping, and indentation auto-fix capstone (**6 rules**, **8 passing fix tests**).

::: playground Start from scratch in the Playground
Open **[ShipGuard · Starting point ↗](playground/?example=shipguard_start)** (it preloads the full *OrderFlow*
repository on the left). Whenever you want to compare your work against the finished chapter, open
**[ShipGuard · Part 1 ↗](playground/?example=shipguard_part_1)**.
:::

::: note Playground or local CLI — your choice
In the **Playground**, click **`+`** next to **RULE DEFINITIONS** to create each `.rspot` file and inspect the
**Findings** and **Plan** tabs. Locally, create the same files in a folder and run `rspot analyze rules.rspot files`
(or click **Export ZIP** in the Playground at any time to download *OrderFlow* and your rules together).
:::

## Step 1: Inspect the *OrderFlow* repository

Before writing any rules, look at the **15 input files** already loaded under **INPUT FILES**:

```text
orderflow/
├── LICENSE                                  # Required repository license
├── infra/permissions.tf                     # Terraform permissions
├── ops/deploy.py                            # Python deploy script (hex key)
├── rego/authz/
│   ├── a.rego                               # OPA Rego rules & permissions
│   └── b.rego                               # Duplicate rule in same directory
└── services/
    ├── billing/
    │   └── appsettings.json                 # Missing dev companion config
    └── orders/
        ├── README.md                        # Service overview
        ├── OrdersController.cs              # C# API with intentional issues
        ├── OrderModule.cs                   # C# usings for Parts 9–11 ordering
        ├── Generated/Client.cs              # Generated code (to exclude)
        ├── appsettings.json                 # Feature flags config
        ├── appsettings.Development.json     # Companion dev config
        ├── routes.flow                      # Custom routing/policy DSL
        ├── prod.env                         # Env vars with ${proto} expansion
        └── teams.owners                     # Service ownership & tier
```

And here is the exact modular policy suite you will build across Parts 1–11:

```text
rules.rspot                    # Entry point: imports + Part 5/6 top-level rules
policies/
├── shared.rspot               # Part 1 (+ Part 3): files, define, shared pattern
├── foundation.rspot           # Part 1: NO_TODO, ServiceMarker, PROD_DEBUG
├── lexical.rspot              # Part 2: presets, doc_comment, int, custom token
├── patterns.rspot             # Part 3: shared pattern, match, report, fixes
├── expressions.rspot          # Part 4: operators, quantifiers, has_comment
├── facts.rspot                # Part 5: fact extraction, per file, unique
├── graphs.rspot               # Part 6: sources for group, resolve, derive, union
├── tests.rspot                # Part 7: 5 inline tests across all test forms
├── ordering.rspot             # Parts 9–11: ordering, grouping & indent fixes
└── ordering-tests.rspot       # Part 11: 8 multi-pass ordering fix tests
```

**What this step is doing:** Confirming your starting workspace is alive. With `Starting point` loaded, click
`rules.rspot` and check the **Findings** tab — you should see `1` info finding (`FOUND_README`) on
`services/orders/README.md@1:1`, proving the engine can read *OrderFlow*.

## Step 2: Create `policies/shared.rspot`

Instead of repeating glob exclusions and string-normalization logic in every rule file, put shared declarations in
one module.

1. Click **`+`** next to **RULE DEFINITIONS** (or create a file locally) named `policies/shared.rspot`.
2. Paste the following content:

```rspot title="policies/shared.rspot"
// policies/shared.rspot — Reusable file sets, define helpers, and shared patterns.

files ProductionCode = "**/*.cs"
  excluding "**/*Tests/**", "**/*.Tests.*/**", "**/obj/**", "**/bin/**"

define component_key(dir) = dir.last("/").lower().replace(".", "_")
define is_prod_env(env) = env in ("prod", "production")
```

**What this step is doing:**

- **`files ProductionCode`** creates a named glob set matching every `.cs` file while excluding test projects and
  build folders. A `source` can reference `ProductionCode` and still append its own extra `excluding` globs.
- **`define component_key(dir)`** extracts the final path segment of a directory, lowercases it, and replaces `.`
  with `_`.
- **`define is_prod_env(env)`** centralizes what counts as a production environment name (`"prod"` or
  `"production"`).

Glob syntax normalizes path separators to `/` and supports:

| Wildcard | Matches | Example |
| --- | --- | --- |
| `**` | Zero or more directories | `**/Generated/**` |
| `*` | Any characters in one path segment | `*Tests` |
| `?` | Exactly one character | `v?.cs` |

::: warning Remember `define` and `excluding` rules
- **Source-level `excluding`** goes right after `from <globs|file_set>` and before `{`; **rule-level `excluding`**
  goes after `forbid`/`unique`/`for each` and before `message`.
- A `source` accepts either one named `files` set **or** comma-separated literal globs — never both.
- `define` bodies may use only parameters, literals, operators, string helpers, and other `define` calls (not
  fact fields, captures, `format(...)`, or cross-fact queries). Calls work in computed fields, `where`, and
  `unless` (not `message` / `why`).
- Symlinked files and directories are always skipped during directory walks.
:::

## Step 3: Create `policies/foundation.rspot`

Now create your first real rules using both `ProductionCode` and the two `define` helpers from Step 2.

1. Add a new definition file named `policies/foundation.rspot`.
2. Paste these two `source` blocks:

```rspot title="policies/foundation.rspot"
// policies/foundation.rspot — Part 1: Sources, file sets, excluding, and define.

source ApiCode from ProductionCode excluding "**/Generated/**" {
  warn NO_TODO
    forbid "TODO"
    message "Resolve TODO in production API code."
    why "Tracked work should reference an issue instead of leaving TODO markers."
    tags "hygiene"
}

source Services from "**/*.flow" {
  fact ServiceMarker per file {
    component = component_key(file.dir)
  }

  warn PROD_DEBUG
    forbid "debug" "=" env:str
    where is_prod_env(env.unquote())
    message "Debug mode must not be enabled in '{env.unquote()}'."
    tags "security", "ci"
}
```

**What this step is doing:**

- **`ApiCode`** inherits `ProductionCode` and adds `excluding "**/Generated/**"`. It flags literal `"TODO"` markers
  in production C# files — skipping `services/orders/Generated/Client.cs` even though line 1 of that file contains
  `// TODO: generated client excluded by file set`.
- **`Services`** scans `**/*.flow`, computes a `ServiceMarker` fact per file using `component_key(file.dir)` (which
  evaluates to `"orders"` for `services/orders`), and runs `PROD_DEBUG` to catch `debug = "prod"` or
  `debug = "production"` using `is_prod_env(...)`.
- Notice that `env` is a `str` token that still includes surrounding double quotes, so we call `env.unquote()` before
  comparing it against `("prod", "production")`.

## Step 4: Wire both modules in `rules.rspot`

Replace the starter rule in `rules.rspot` so it becomes the entry point for your multi-file suite:

```rspot title="rules.rspot"
// ShipGuard · Part 1: Suites, file sets & sources
import "policies/shared.rspot"
import "policies/foundation.rspot"
```

**What this step is doing:**

- **Relative imports:** Each `import` resolves relative to the file containing it, never the working directory.
- **Depth-first, once each:** Even when multiple files import `policies/shared.rspot`, rSpot loads each canonical
  file exactly once — rules and tests are never duplicated.
- **Order-independent linking:** Top-level `files`, `define`, shared `pattern`, `derive`, `group`, and join rules
  compile after every imported file finishes loading.
- **Glob independence:** `source` globs always resolve relative to the target `<dir>` passed to `rspot analyze`.
- **Exact error locations:** Missing imports and cycles point to the import string; editing any imported file
  automatically invalidates `.spot-cache/`.

::: note Contextual keywords & optional semicolons
An optional semicolon may follow each `import`. `define`, `files`, and `per` remain valid as capture, field, and
fact names outside declaration positions.
:::

## Step 5: Verify findings and inspect the `Plan`

1. In the Playground, open the **Findings** tab (or click **Run analysis** / press **Ctrl + Enter**).
   With the local CLI, run:

```sh
rspot analyze rules.rspot . --no-cache
```

You should see **2 warnings** across **3 analyzed files** (`0` errors, `0` info):

| Rule | Location | Message |
| --- | --- | --- |
| `NO_TODO` | `services/orders/OrdersController.cs@1:5` | Resolve TODO in production API code. |
| `PROD_DEBUG` | `services/orders/routes.flow@2:1` | Debug mode must not be enabled in 'prod'. |

Notice that `services/orders/Generated/Client.cs` is **not** flagged because `excluding "**/Generated/**"` skipped
it!

2. Now open the **Plan** tab in the Playground (or run `rspot plan`):

```sh
rspot plan rules.rspot
rspot plan --verbose rules.rspot
```

Confirm you see rSpot's six ordered phases:

1. **Definition files (load order):** `rules.rspot`, `policies/shared.rspot`, `policies/foundation.rspot`.
2. **Definitions:** `component_key(dir)` and `is_prod_env(env)`, plus `expanded:` lines where they are called.
3. **File sets:** `ProductionCode` and the resolved globs on `ApiCode`.
4. **Scan & extract:** `ApiCode` and `Services`, with their exclusions, facts, and local rules.
5. **Derive & compute:** (empty until Part 6).
6. **Cross-file & cross-source rules:** (empty until Part 5).

Pass `-v` / `--verbose` to also inspect lowered internal token and pattern IR counts per source.

::: playground Explore standalone Part 1 examples
Want smaller isolated sandboxes? Try [`modular`](playground/?example=modular),
[`file_sets`](playground/?example=file_sets), [`exclude_generated`](playground/?example=exclude_generated), and
[`named_expressions`](playground/?example=named_expressions).
:::

::: checkpoint Part 1 complete — ready for Part 2
You built `policies/shared.rspot`, `policies/foundation.rspot`, and `rules.rspot`, and verified **2 warnings**
(`NO_TODO` and `PROD_DEBUG`) with `Generated/Client.cs` excluded. In Part 2, you teach ShipGuard to see through
comments, strings, and interpolations so `NO_TODO` and `DateTime.Now` rules stop misfiring on noise.
:::
