# Part 5: Structured Facts, Uniqueness & Joins

Local `forbid` rules inspect one match at a time. When you need to catch duplicates across files, check companion
files, verify containment inside a block, or require a repository `LICENSE`, **extract a `fact` once** and run
cross-file rules over the records.

In this chapter you will create `policies/facts.rspot` and add ShipGuard's first **top-level join rules** directly
inside `rules.rspot`.

::: playground Compare against the Part 5 checkpoint
Keep building from Part 4, or load **[ShipGuard · Part 5 ↗](playground/?example=shipguard_part_5)** to inspect
the finished files and the **Facts** tab live.
:::

## Step 1: Create `policies/facts.rspot`

rSpot extracts facts inside a `source` in three ways:

1. **`fact Name match <pattern> { ... }`** — one record per pattern match, with optional computed fields.
2. **`fact Name match <outer> braces match (<inner>)`** — one record per inner match inside a balanced delimiter.
3. **`fact Name per file { ... }`** — exactly one record per matching file (even empty files), at line `1`.

1. Click **`+`** next to **RULE DEFINITIONS** and create `policies/facts.rspot`.
2. Paste these five sources covering JSON, Rego, `.flow`, and `LICENSE`:

```rspot title="policies/facts.rspot"
// policies/facts.rspot — Part 5: Facts, nested match, per file, unique, joins.

source JsonConfig from "**/appsettings.json" {
  preset json

  fact FlagOverride match "\"feature_flags\"" ":" braces match (key:str ":") {
    clean_key = key.unquote()
  }

  fact Settings per file

  warn BANNED_FLAG
    for each f in FlagOverride
    where f.clean_key == "allowPlainText"
    message "Banned feature flag '{f.clean_key}' in '{f.file.name}'."
    tags "security", "ci"
}

source DevConfig from "**/appsettings.Development.json" {
  fact Settings per file
}

source RegoPolicy from "**/*.rego" {
  ignore comments "#"
  fact Rule match "rule" name:ident "{"
  fact AllowRule match "allow" name:ident body:braces
  fact SharedCall match "shared" "." fn:ident

  error DUPLICATE_RULE
    unique Rule by (file.dir, name)
    message "Duplicate rule '{name}' in package '{file.dir}'."
    tags "policy"
}

source FlowDocs from "**/*.flow" {
  ignore comments "#"
  fact Endpoint match "route" verb:ident path:str handler:ident
  fact DocEntry match "doc" verb:ident path:str
}

source RepoLicense from "LICENSE" {
  fact File per file
}
```

**What this step is doing:**

- **`JsonConfig.FlagOverride`** extracts keys strictly inside `"feature_flags": { ... }`. In
  `services/orders/appsettings.json`, `"allowPlainText": true` on line 3 triggers `BANNED_FLAG`, while
  `"allowPlainText": false` inside `"examples": { ... }` on line 6 is ignored!
- **`JsonConfig.Settings` & `DevConfig.Settings`** emit one `per file` record for every `appsettings.json` and
  `appsettings.Development.json` so Step 2 can compare directories.
- **`RegoPolicy`** checks `unique Rule by (file.dir, name)` across all `.rego` files. Both `rego/authz/a.rego` and
  `rego/authz/b.rego` declare `rule allow_read { }`, so it keeps the first (sorted by `file.path`, then byte offset)
  and flags `b.rego@2:1`. (`unique` templates may reference only fields listed in `by (...)`.)
- **`FlowDocs`** extracts `Endpoint` and `DocEntry` records for cross-referencing in Step 2.
- **`RepoLicense`** emits a `per file` record for `LICENSE` so Step 2 can verify the repository has one.

### All nine implicit metadata fields

| Field | Meaning | Local field | `for each` | `unique` | Join / `group` / `derive` |
| --- | --- | --- | --- | --- | --- |
| `file.path` | Repo-relative path (`/`) | Yes | Yes | Yes | Yes |
| `file.dir` | Parent directory | Yes | Yes | Yes | Yes |
| `file.name` | Filename with extension | Yes | Yes | Yes | Yes |
| `file.ext` | Extension without dot | Yes | Yes | Yes | Yes |
| `line` | 1-based start line | No | Yes | Yes | Yes |
| `end_line` | 1-based inclusive end line | No | Cross-fact only | No | Yes |
| `start` | 0-based byte start (int) | No | Yes | Yes | Yes |
| `end` | 0-based exclusive byte end (int) | No | Yes | Yes | Yes |
| `span` | `"start..end"` text | No | Yes | Yes | Yes |

::: tip Prefer integer `start` / `end` over text `span`
Text `span` sorts `"7..14"` **after** `"15..24"`. Integer `start` compares `7 < 15` numerically, and `<`/`<=`/`>`/`>=`
on `span` are rejected at compile time.
:::

## Step 2: Add top-level joins and `require any` to `rules.rspot`

Cross-source rules run **after** every `source` finishes extracting, so they live at the top level (outside any
`source` block). Update `rules.rspot`:

```rspot title="rules.rspot"
// ShipGuard · Part 5: Facts, uniqueness & joins
import "policies/shared.rspot"
import "policies/facts.rspot"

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
```

**What this step is doing:**

- **`MISSING_DEV_CONFIG`** uses `require Left matching Right on (file.dir)`. `services/orders` has both files, so
  it passes; `services/billing` only has `appsettings.json`, so it flags `services/billing/appsettings.json@1:1`.
  (Join messages can read *every* field and metadata of the left fact, not just join keys.)
- **`SHARED_IN_ALLOW`** uses a positional relation (`within`). In `forbid ... within`, templates and `unless` also
  gain **`parent.<field>`** from the innermost enclosing right fact — reporting `called inside 'check' (line 3)`.
- **`UNDOCUMENTED_ENDPOINT`** checks every `FlowDocs.Endpoint` against `FlowDocs.DocEntry` and carves out an
  explicit waiver with `unless verb == "OPTIONS"`. So `route OPTIONS "/health"` passes, while `route GET "/orders"`
  fires `UNDOCUMENTED_ENDPOINT`.
- **`MISSING_LICENSE`** uses `require any` to enforce repository-wide presence. It stays silent while `LICENSE`
  exists; if missing, it emits an **unlocated** finding under `Repository` (JSON `null`, SARIF omits `locations`).

### All five positional relations & `unless` waivers

| Relation | True when (same `file.path`; never matches self) |
| --- | --- |
| `within <Right>` | `right.start <= left.start && left.end <= right.end` |
| `before <Right>` | `left.end <= right.start` |
| `after <Right>` | `right.end <= left.start` |
| `same line as <Right>` | `left.line <= right.end_line && right.line <= left.end_line` |
| `adjacent to <Right>` | `left.end_line + 1 == right.line \|\| right.end_line + 1 == left.line` |

You can attach one or more `unless` clauses before `message` using an expression (`unless verb == "OPTIONS"`),
a key match (`unless matching Waivers.Waiver on (path)`), or any positional relation (`unless within ...`).

::: note `require any` constraints
`message` and `why` cannot contain fact placeholders, inline `spot:ignore` cannot suppress `require any`, and inline
tests omit `at <line>` (write `expect MISSING_LICENSE`).
:::

## Step 3: Verify findings and inspect the `Facts` tab

1. Open **Findings** (or run `rspot analyze rules.rspot . --no-cache`). You should see **5 findings**
   (`2` errors, `2` warnings, `1` info) across **7 analyzed files**:

| Rule | Location | Message |
| --- | --- | --- |
| `DUPLICATE_RULE` | `rego/authz/b.rego@2:1` | Duplicate rule 'allow_read' in package 'rego/authz'. |
| `UNDOCUMENTED_ENDPOINT` | `services/orders/routes.flow@6:1` | Endpoint 'GET /orders' is undocumented. |
| `BANNED_FLAG` | `services/orders/appsettings.json@3:5` | Banned feature flag 'allowPlainText' in 'appsettings.json'. |
| `MISSING_DEV_CONFIG` | `services/billing/appsettings.json@1:1` | Missing `appsettings.Development.json`. |
| `SHARED_IN_ALLOW` | `rego/authz/a.rego@3:15` | shared.is_admin called inside 'check' (line 3). |

2. Open the **Facts** tab in the Playground (or run `rspot inspect rules.rspot .`) to verify every extracted record
   (`FlagOverride`, `Settings`, `Rule`, `AllowRule`, `SharedCall`, `Endpoint`, `File`).

::: playground Explore standalone Part 5 examples
Try [`per_file_facts`](playground/?example=per_file_facts),
[`duplicate_rules`](playground/?example=duplicate_rules), [`unused_imports`](playground/?example=unused_imports),
[`env_var_reads`](playground/?example=env_var_reads), [`deprecated_helpers`](playground/?example=deprecated_helpers),
[`helpers_in_allow`](playground/?example=helpers_in_allow),
[`declaration_order`](playground/?example=declaration_order),
[`audit_annotations`](playground/?example=audit_annotations), [`same_line_order`](playground/?example=same_line_order),
[`rule_exemptions`](playground/?example=rule_exemptions), and [`require_any`](playground/?example=require_any).
:::

::: checkpoint Part 5 complete — ready for Part 6
ShipGuard now extracts structured facts, catches cross-file duplicates, joins across directories and positions,
exempts waivers with `unless`, and verifies `LICENSE` presence. Next, you build **bucket totals, recursive
placeholder expansion, multi-source derived graphs, cycle detection, and cross-language unions**!
:::
