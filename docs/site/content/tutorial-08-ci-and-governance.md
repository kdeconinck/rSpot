# Part 8: Governance, Reports, Baselines & CI

A great policy suite is useless if it breaks builds on day one or buries developers in noise. In this final chapter,
we roll out **ShipGuard** safely across *OrderFlow* using inline suppressions, rule tags, baselines, all **five
report formats**, caching, parallelism, GitHub Actions, Docker, and WebAssembly embedding.

::: playground Open the complete ShipGuard suite in the Playground
Load **[ShipGuard · Part 8 ↗](playground/?example=shipguard_part_8)** to explore every rule, inline test,
suppressed `spot:ignore` hit, tag, and auto-fix together on the complete *OrderFlow* repository!
:::

## Inline suppressions (`spot:ignore`)

Let engineers approve rare, reviewed exceptions right beside the code inside any comment declared by
`ignore comments`:

```csharp
// spot:ignore NO_LOCAL_NOW -- legacy billing snapshot, ticket #482
var legacy = DateTime.Now;

var other = DateTime.Now; // spot:ignore NO_LOCAL_NOW, USE_UTC : approved
/* spot:ignore * */ var raw = DateTime.Now;
```

- Trailing comments and prefix block comments suppress findings on the **same line**.
- Standalone line/block comments suppress findings on the **immediately following line**.
- List multiple IDs separated by commas or spaces, or `*` for all rules. Add an optional reason after `--` or `:`.
- Applies across `forbid`, `for each`, `unique`, joins, `group`, and `derive` rules in `analyze`, `test`, and
  `rspot-wasm` (not unlocated `require any` findings).
- Pass `--show-suppressed` to print suppressed findings and their reasons in text output.

## Rule `tags` & CLI filtering

Attach optional tags after `message` (and optional `why`) on any rule type:

```rspot
source Sec from "**/*.cs" {
  preset csharp

  error NO_UNSAFE_EVAL
    forbid "eval" parens
    message "Avoid dynamic eval."
    why "Dynamic execution introduces injection risk."
    tags "security", "ci"
}

test "Flags eval call." on Sec """
  eval(input);
""" expect NO_UNSAFE_EVAL at 1
```

Slice any run from the CLI:

```sh
rspot analyze policies/rules.rspot . --select tag:security --ignore LEGACY_WARN
rspot analyze policies/rules.rspot . --severity warn
```

`--ignore` always takes precedence over `--select`. Only remaining non-suppressed, non-baselined `error` findings
make `analyze` exit `1`.

## Incremental adoption with baselines

Adopt ShipGuard on a huge legacy repo without fixing 400 old findings on day one:

```sh
# 1. Snapshot today's accepted findings (exits 0 even with errors).
rspot analyze policies/rules.rspot . --write-baseline .rspot/baseline.json

# 2. Commit the baseline, then fail CI only on NEW error findings.
rspot analyze policies/rules.rspot . --baseline .rspot/baseline.json
```

Fingerprints hash `(ruleId, normalized matched text, normalized message)` — **not line numbers** — so moving code
around does not invalidate entries, while adding a new duplicate beyond the recorded `count` still fails!
`--baseline` and `--write-baseline` cannot be combined, and `--write-baseline` cannot be combined with `--fix`.

## All five report formats

```sh
rspot analyze policies/rules.rspot . --show-snippets --group-by diagnostic
rspot analyze policies/rules.rspot . --format json --no-cache > findings.json
rspot analyze policies/rules.rspot . --format sarif --show-snippets --no-cache > findings.sarif
rspot analyze policies/rules.rspot . --format html --show-snippets --no-cache > findings.html
rspot analyze policies/rules.rspot . --format github --no-cache
```

| Format | Best for | Key detail |
| --- | --- | --- |
| `text` | Local terminal | Grouped by `file` or `diagnostic`, ANSI color, snippets, `(N suppressed, M baselined)` |
| `json` | Custom tooling | `version: 1`, `diagnostics` (with nullable `why` and `fix`), `summary` |
| `sarif` | Code scanning | SARIF 2.1.0, `columnKind: "unicodeCodePoints"`, `fixes`, `contextRegion` |
| `html` | Sharing & triage | Offline dashboard, search/group, SARIF import & merge, `fix available` pill |
| `github` | Pull requests | `::error` / `::warning` / `::notice` workflow commands, zero extra permissions |

## Production CI workflow

```yaml
name: ShipGuard policies
on: [push, pull_request]
jobs:
  policies:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v6
      - name: Test ShipGuard rules
        run: docker run --rm -v "$PWD:/work:ro" ghcr.io/kdeconinck/rspot:v1.7.0 test policies/rules.rspot
      - name: Analyze repository
        run: >-
          docker run --rm -v "$PWD:/work:ro" ghcr.io/kdeconinck/rspot:v1.7.0
          analyze policies/rules.rspot . --format github --baseline .rspot/baseline.json --no-cache
```

### Runtime behavior you can rely on

- **Parallel execution:** When scanning **16 or more files**, per-file work runs in parallel across available CPU
  threads with deterministic diagnostic ordering.
- **Caching:** By default, per-file results cache under `<dir>/.spot-cache/`. Any change to a file, path, or
  imported `.rspot` definition invalidates entries. Use `--no-cache` for disposable CI runs or read-only mounts.
- **Strict UTF-8:** Non-UTF-8 files fail loudly with exit `1` rather than silently skipping bytes.
- **Automatic color:** Enabled on TTY stdout; disabled when piped, with `NO_COLOR` non-empty, or `-n`/`--no-color`.

## Embed ShipGuard in the browser (`rspot-wasm`)

Use the same engine inside an internal developer portal or docs site with zero backend:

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

| rSpot v1.7.0 feature area | Covered in |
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

::: playground Explore every single feature interactively
Try [`inline_suppressions`](playground/?example=inline_suppressions), [`rule_tags`](playground/?example=rule_tags),
[`csharp_duplicate_routes`](playground/?example=csharp_duplicate_routes), and
[`csharp_opa_routes`](playground/?example=csharp_opa_routes) — or browse every workspace in the
[playground guide](playground-guide.md)!
:::

::: checkpoint Tutorial complete!
Congratulations — you have walked through **every single feature** of rSpot v1.7.0! Bookmark the
[policy language reference](language.md) and [CLI reference](cli.md) for quick lookups whenever you write new rules.
:::
