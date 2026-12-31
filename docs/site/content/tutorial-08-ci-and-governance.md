# Part 8: Assemble the Complete Suite, Reports & CI

In this final chapter you put **every** module you built in Parts 1–7 together into one production ShipGuard suite,
verify all **30 active findings**, **1 suppressed finding**, and **5 passing tests**, and learn how to roll it out
safely with inline suppressions, tags, baselines, all **five report formats**, GitHub Actions, and WebAssembly.

::: playground Open the finished ShipGuard suite
Load **[ShipGuard · Part 8 ↗](playground/?example=shipguard_part_8)** to explore the complete assembled suite on
*OrderFlow* live!
:::

## Step 1: Assemble the final `rules.rspot`

Replace `rules.rspot` so it imports all eight modules and includes the top-level rules from Parts 5 and 6:

```rspot title="rules.rspot"
// ShipGuard · Part 8: Complete polyglot policy suite
import "policies/shared.rspot"
import "policies/foundation.rspot"
import "policies/lexical.rspot"
import "policies/patterns.rspot"
import "policies/expressions.rspot"
import "policies/facts.rspot"
import "policies/graphs.rspot"
import "policies/tests.rspot"

// Top-level joins & repository presence (Part 5).
warn MISSING_DEV_CONFIG
  require JsonConfig.Settings matching DevConfig.Settings on (file.dir)
  message "Directory '{file.dir}' is missing 'appsettings.Development.json'."
  tags "config"

info SHARED_IN_ALLOW
  forbid RegoPolicy.SharedCall within RegoPolicy.AllowRule
  message "shared.{fn} called inside '{parent.name}' (line {line})."
  tags "policy"

error UNDOCUMENTED_ENDPOINT
  require FlowDocs.Endpoint matching FlowDocs.DocEntry on (verb, path)
  unless verb == "OPTIONS"
  message "Endpoint '{verb} {path.unquote()}' is undocumented."
  tags "api"

error MISSING_LICENSE
  require any RepoLicense.File
  message "The repository has no LICENSE file."
  why "Every repository must declare a license."
  tags "compliance"

// Top-level aggregation, resolve, derive, transitive & union rules (Part 6).
error POOL_WEIGHT_INVALID
  group Pools.Backend by (pool)
  where sum(weight) != 100
  message "Pool '{pool}' weights sum to {sum(weight)}, expected 100."
  tags "reliability"

error INSECURE_EXPANDED_URL
  for each s in Vars.Setting
  where s.key == "endpoint" && s.expanded.startsWith("http://")
  message "Resolved endpoint '{s.expanded}' must use https://."
  tags "security", "ci"

derive Graph.RouteHandler from Pools.RouteLink
  join HandlerSource.Handler as h on (handler == name) {
    service = h.svc
  }

derive Graph.RouteService from Graph.RouteHandler
  left join Owners.Service as s on (service == name)

error LEGACY_OR_MISSING_SERVICE
  for each r in Graph.RouteService
  where !r.s.matched || r.s.tier == "legacy"
  message "Route '{r.path.unquote()}' targets missing or legacy service '{r.service}'."
  tags "architecture"

derive Pools.Cycles from Pools.Edge
  transitive on (to == from) as end
  max depth 8
  where from == end.to

error CIRCULAR_DEP
  for each c in Pools.Cycles
  message "Circular dependency involving '{c.from}' ({c.depth} hop(s))."
  tags "architecture"

derive All.Permission from HandlerSource.Permission
  union RegoPerm.Permission
  union TfPerm.Permission

error DUPLICATE_PERMISSION
  group All.Permission by (name)
  where count() > 1
  message "Permission '{name}' is declared more than once ({count} times)."
  tags "security"
```

**What to verify right now:**

1. Open **Tests** (or run `rspot test rules.rspot`) → **`Tests: 5 passed, 0 failed`**.
2. Open **Findings** (or run `rspot analyze rules.rspot . --no-cache --show-suppressed`) →
   **`Analyzed 13 file(s): 11 error(s), 16 warning(s), 3 info (1 suppressed)`**.
   Notice `LICENSE` and `README.md` are untouched by local rules except `RepoLicense` (which succeeds silently),
   `OrderModule.cs` stays clean until Parts 9–11, and `Generated/Client.cs` is excluded by
   `ProductionCode excluding "**/Generated/**"`.

## Step 2: Review inline suppressions (`spot:ignore`)

In `OrdersController.cs`, line 6 waives line 7's `DateTime.Now`:

```csharp
// spot:ignore NO_LOCAL_NOW -- legacy snapshot, ticket #482
var legacy = DateTime.Now;
```

- Trailing comments and prefix block comments suppress the **same line**.
- Standalone line/block comments suppress the **immediately following line**.
- Separate multiple IDs with commas or spaces, or use `*` for all rules. Add a reason after `--` or `:`.
- Works across `forbid`, `for each`, `unique`, joins, `group`, and `derive` in `analyze`, `test`, and `rspot-wasm`
  (not unlocated `require any` findings).
- Toggle **Suppressed** in the Playground or pass `--show-suppressed` on the CLI to audit every waiver.

## Step 3: Filter runs with rule `tags` and severities

Every ShipGuard rule carries `tags` such as `"security"`, `"ci"`, `"reliability"`, `"api"`, `"policy"`, or
`"compliance"`. Slice the suite without editing any `.rspot` file:

```sh
rspot analyze rules.rspot . --select tag:security --no-cache
rspot analyze rules.rspot . --select tag:ci --ignore HARDCODED_HEX_KEY --no-cache
rspot analyze rules.rspot . --severity warn --no-cache
```

`--ignore` always overrides `--select`. Only remaining non-suppressed, non-baselined `error` findings cause
`analyze` to exit `1`.

## Step 4: Adopt incrementally with baselines

When rolling ShipGuard out onto an existing repository with legacy findings, snapshot today's errors first:

```sh
# 1. Snapshot accepted findings (exits 0 even when errors exist).
rspot analyze rules.rspot . --write-baseline .rspot/baseline.json --no-cache

# 2. Commit the baseline; CI now fails only on NEW error findings.
rspot analyze rules.rspot . --baseline .rspot/baseline.json --no-cache
```

Fingerprints hash `(ruleId, normalized matched text, normalized message)` — **not line numbers** — so moving code
around does not invalidate entries, while adding a new duplicate beyond the recorded `count` still fails!
`--baseline` and `--write-baseline` cannot be combined, and `--write-baseline` cannot be combined with `--fix`.

## Step 5: Generate all five report formats

```sh
rspot analyze rules.rspot . --show-snippets --group-by diagnostic
rspot analyze rules.rspot . --format json --no-cache > findings.json
rspot analyze rules.rspot . --format sarif --show-snippets --no-cache > findings.sarif
rspot analyze rules.rspot . --format html --show-snippets --no-cache > findings.html
rspot analyze rules.rspot . --format github --no-cache
```

| Format | Best for | Key detail |
| --- | --- | --- |
| `text` | Local terminal | Grouped by `file` or `diagnostic`, ANSI color, snippets, `(N suppressed, M baselined)` |
| `json` | Custom tooling | `version: 1`, `diagnostics` (nullable `why` and `fix`), `summary` |
| `sarif` | Code scanning | SARIF 2.1.0, `columnKind: "unicodeCodePoints"`, `fixes`, `contextRegion` |
| `html` | Sharing & triage | Offline dashboard, search/group, SARIF import & merge, `fix available` pill |
| `github` | Pull requests | `::error` / `::warning` / `::notice` workflow commands, zero extra permissions |

## Step 6: Automate ShipGuard in CI

Save this workflow as `.github/workflows/shipguard.yml`:

```yaml
name: ShipGuard policies
on: [push, pull_request]
jobs:
  policies:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v6
      - name: Test ShipGuard rules
        run: docker run --rm -v "$PWD:/work:ro" ghcr.io/kdeconinck/rspot:v1.9.0 test rules.rspot
      - name: Analyze repository
        run: >-
          docker run --rm -v "$PWD:/work:ro" ghcr.io/kdeconinck/rspot:v1.9.0
          analyze rules.rspot . --format github --baseline .rspot/baseline.json --no-cache
```

Runtime guarantees in CI:

- **Parallel execution:** With **16 or more files**, per-file work runs in parallel with deterministic ordering.
- **Caching:** Per-file results cache under `<dir>/.spot-cache/` and invalidate when any file or imported `.rspot`
  definition changes. Use `--no-cache` for disposable CI runs or read-only mounts.
- **Strict UTF-8:** Non-UTF-8 files fail loudly with exit `1` instead of skipping bytes silently.
- **Automatic color:** Enabled on TTY stdout; disabled when piped, with `NO_COLOR` non-empty, or `-n`/`--no-color`.

## Step 7: Embed ShipGuard in the browser (`rspot-wasm`)

Run the same compiled policy engine in an internal portal or docs site with zero backend:

```js
import { createEngine } from "./browser.mjs";

const response = await fetch("./rspot_wasm.wasm");
const engine = await createEngine(await response.arrayBuffer());
const result = engine.analyze(
  {
    entry: "rules.rspot",
    files: [{ path: "rules.rspot", text: 'source t from "**/*.txt" { warn W forbid "TODO" message "Fix" }' }],
  },
  [{ path: "notes.txt", text: "TODO: review" }],
);
console.log(result);
```

See the [WebAssembly API reference](browser-api.md) for all eight methods (`tokenize`, `parse`, `inspect`,
`inspectAll`, `plan`, `test`, `analyze`, `suppressed`) and the raw binary frame ABI.

## 100% ShipGuard feature checklist

| rSpot v1.9.0 feature area | Built in |
| --- | --- |
| `import`, `files`, `excluding`, `source`, `define`, `plan` | [Part 1](tutorial-01-foundation.md) |
| `preset`, `ignore`, `doc_comment`, 8 built-ins, `token`, `tokenize` | [Part 2](tutorial-02-lexical-surface.md) |
| Shared `pattern`, lookarounds, `report`, nested `match`, 5 `fix` forms | [Part 3](tutorial-03-patterns-and-fixes.md) |
| `.indent`, `line_indent`, `next_indent`, `--fix`, `rspot parse` | [Part 3](tutorial-03-patterns-and-fixes.md) |
| Operators, `format`, `contains`, quantifiers, `has_comment` | [Part 4](tutorial-04-expressions-and-helpers.md) |
| All 16 string helper methods | [Part 4](tutorial-04-expressions-and-helpers.md) |
| `fact`, `per file`, 9 metadata fields, `unique`, joins | [Part 5](tutorial-05-facts-and-joins.md) |
| 5 positional relations, `parent.*`, `unless`, `require any` | [Part 5](tutorial-05-facts-and-joins.md) |
| `group`, `sum()`, `exists`, `lookup`, `resolve()` | [Part 6](tutorial-06-graphs-and-aggregation.md) |
| `derive`, `join`, `left join`, `transitive`, `max depth`, `union` | [Part 6](tutorial-06-graphs-and-aggregation.md) |
| Single/multi/repo/fix tests, 5 debug stages, playground, ZIP | [Part 7](tutorial-07-testing-and-debugging.md) |
| `spot:ignore`, `tags`, filters, baselines, 5 formats, CI, WASM | [Part 8](tutorial-08-ci-and-governance.md) |
| Multi-line ordering, grouping & spacing detection | [Part 9](tutorial-09-ordering-detection.md) |
| Iterative swap fixes, `fix before`, `fix after` | [Part 10](tutorial-10-ordering-fixes.md) |
| `next_indent`, `.indent()`, 8 multi-pass fix tests | [Part 11](tutorial-11-grouping-and-indent.md) |

::: checkpoint Part 8 complete — continue to Parts 9–11!
You built the entire core **ShipGuard** suite from `Starting point` to **30 active findings**, **1 suppressed
finding**, and **5 passing inline tests** — covering **100% of rSpot v1.9.0**. Ready for a deeper multi-pass
auto-fix challenge? Continue to **[Part 9: Detecting Order & Group Violations](tutorial-09-ordering-detection.md)**
to build a full `using` ordering, grouping, and indentation suite using `fix before`, `fix after`,
`line_indent(...)`, `next_indent(...)`, and `.indent(...)`.
:::
