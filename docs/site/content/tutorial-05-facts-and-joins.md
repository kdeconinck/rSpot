# Part 5: Structured Facts, Uniqueness & Joins

Local `forbid` rules inspect one match at a time. When you want to check duplicates across files, ensure every
config has a companion file, or enforce declaration order and containment, **extract a `fact` once** and reason
over the records.

::: playground Open Part 5 in the Playground
Load **[ShipGuard · Part 5 ↗](playground/?example=shipguard_part_5)** to inspect extracted facts, `unique`,
`require`/`forbid matching`, `within` (`parent.*`), `unless`, and `require any` live.
:::

## Extract facts three ways

rSpot gives you three ways to emit `fact` records inside a `source`:

1. **`fact Name match <pattern> { ... }`** — one record per pattern match, with optional computed fields.
2. **`fact Name match <outer> braces match (<inner>)`** — one record per inner match inside a balanced delimiter,
   carrying both outer and inner captures.
3. **`fact Name per file { ... }`** — exactly one record for every matching file (even empty or comment-only
   files!), anchored at line `1` with span `0..0`.

```rspot
source FactsDemo from "**/*.json" {
  preset json

  fact FlagOverride match "\"feature_flags\"" ":" braces match (key:str ":") {
    clean_key = key.unquote()
  }

  fact ConfigFile per file {
    is_root = file.dir == ""
  }

  warn BANNED_FLAG
    for each f in FlagOverride
    where f.clean_key == "allowPlainText"
    message "Banned feature flag '{f.clean_key}' in '{f.file.name}'."
}

test "Extracts nested flag override inside balanced object." on FactsDemo """
  { "feature_flags": { "allowPlainText": true } }
""" expect BANNED_FLAG at 1

test "Ignores same key outside feature_flags." on FactsDemo """
  { "examples": { "allowPlainText": false } }
""" expect none
```

## All nine implicit metadata fields

Every extracted fact automatically carries implicit metadata fields. Availability depends on where you read them:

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

## Catch duplicates with `unique ... by (...)`

`unique` checks a fact across **every matching file** in its `source`. It sorts deterministically by `file.path` and
byte offset, keeps the first occurrence, and flags every later duplicate:

```rspot
source Policy from "**/*.rego" {
  ignore comments "#"
  fact Rule match "rule" name:ident "{"

  error DUPLICATE_RULE
    unique Rule by (file.dir, name)
    message "Duplicate rule '{name}' in package '{file.dir}'."
    why "Rule names must be unique within each package directory."
}

test "Reports duplicate across files in same directory." {
  file "authz/a.rego" = """
    rule allow_read { }
  """;
  file "authz/b.rego" = """
    rule allow_read { }
  """;
  expect DUPLICATE_RULE at 1
}

test "Allows same name in different directories." {
  file "authz/a.rego" = """
    rule allow_read { }
  """;
  file "billing/b.rego" = """
    rule allow_read { }
  """;
  expect none
}
```

Templates on `unique` rules may only reference fields listed in `by (...)`.

## Cross-source joins: `require` & `forbid matching`

Place joins **outside** `source` blocks so they run after every referenced source finishes extracting:

- **`require Left matching Right on (keys)`** — flags any left fact with **no** matching right fact.
- **`forbid Left matching Right on (keys)`** — flags any left fact that **does** match a right fact.

In top-level `require`/`forbid ... matching`, join keys must share the same field name on both sides. Messages and
`why` templates can read **every field and metadata** of the left fact — not just the join keys!

```rspot
source ProdCfg from "**/appsettings.json" {
  fact Settings per file
}

source DevCfg from "**/appsettings.Development.json" {
  fact Settings per file
}

warn MISSING_DEV_CONFIG
  require ProdCfg.Settings matching DevCfg.Settings on (file.dir)
  message "Directory '{file.dir}' is missing 'appsettings.Development.json'."

test "Reports directory missing dev config." {
  file "services/billing/appsettings.json" = """{}""";
  expect MISSING_DEV_CONFIG at 1
}

test "Passes when both files exist." {
  file "services/orders/appsettings.json" = """{}""";
  file "services/orders/appsettings.Development.json" = """{}""";
  expect none
}
```

## All five positional relations

Replace `matching ... on (...)` with a positional relation to relate two facts inside the **same file** (when both
sides reference the same `Source.Fact`, a fact never matches itself):

| Relation | True when (same `file.path`) |
| --- | --- |
| `within <Right>` | `right.start <= left.start && left.end <= right.end` |
| `before <Right>` | `left.end <= right.start` |
| `after <Right>` | `right.end <= left.start` |
| `same line as <Right>` | `left.line <= right.end_line && right.line <= left.end_line` |
| `adjacent to <Right>` | `left.end_line + 1 == right.line \|\| right.end_line + 1 == left.line` |

For **`forbid ... within`**, templates and `unless` clauses also gain `parent.<field>` (fields and metadata of the
innermost enclosing right fact). `parent.*` is not available on `require ... within` because no container matched.

```rspot
source Rego from "**/*.rego" {
  ignore comments "#"
  fact AllowRule match "allow" name:ident body:braces
  fact SharedCall match "shared" "." fn:ident
}

info SHARED_IN_ALLOW
  forbid Rego.SharedCall within Rego.AllowRule
  message "shared.{fn} called inside '{parent.name}' (line {line})."

test "Reports shared helper inside allow rule." {
  file "policy.rego" = """
    allow check { shared.is_admin }
  """;
  expect SHARED_IN_ALLOW at 1
}
```

## Carve out explicit waivers with `unless`

Attach one or more `unless` clauses before `message` on any `require` or `forbid` join. If **any** `unless`
matches the left fact, it is skipped:

1. **Expression:** `unless verb == "OPTIONS"` (over left-fact fields, metadata, and `parent.*` for
   `forbid ... within`).
2. **Matching:** `unless matching Waivers.Waiver on (path)`.
3. **Positional:** `unless within Api.GeneratedBlock` (also `before`, `after`, `same line as`, `adjacent to`).

```rspot
source ApiDoc from "**/*.api" {
  ignore comments "//"
  fact Endpoint match verb:ident path:str
  fact DocEntry match "doc" verb:ident path:str
  fact Generated match "@generated" br:braces
}

error UNDOCUMENTED_ENDPOINT
  require ApiDoc.Endpoint matching ApiDoc.DocEntry on (verb, path)
  unless verb == "OPTIONS"
  unless within ApiDoc.Generated
  message "Endpoint '{verb} {path.unquote()}' is undocumented."

test "Exempts OPTIONS endpoints." {
  file "routes.api" = """
    OPTIONS "/health"
  """;
  expect none
}

test "Flags undocumented GET endpoint." {
  file "routes.api" = """
    GET "/orders"
  """;
  expect UNDOCUMENTED_ENDPOINT at 1
}
```

## Repository-level presence: `require any`

Some requirements apply to the repository as a whole, not a specific line — like guaranteeing a `LICENSE` file:

```rspot
source RepoLicense from "LICENSE" {
  fact File per file
}

error MISSING_LICENSE
  require any RepoLicense.File
  message "The repository has no LICENSE file."
  why "Every repository must declare a license."
  tags "compliance"

test "Reports missing LICENSE file." {
  file "README.md" = """# OrderFlow""";
  expect MISSING_LICENSE
}

test "Passes when LICENSE exists." {
  file "LICENSE" = """Copyright 2026""";
  expect none
}
```

- Pairs cleanly with `per file` (even an empty file satisfies it) and also accepts derived facts.
- Emits an **unlocated** repository-level finding: text & HTML group under `Repository`, JSON sets location fields
  to `null`, SARIF omits `locations`, GitHub omits `file`/`line`/`endLine`.
- `message` and `why` cannot contain fact placeholders; inline `spot:ignore` cannot suppress it.
- Inline tests omit `at <line>` and write `expect RULE`.

::: playground Try Part 5 concepts live
Explore [`per_file_facts`](playground/?example=per_file_facts),
[`duplicate_rules`](playground/?example=duplicate_rules),
[`unused_imports`](playground/?example=unused_imports), [`env_var_reads`](playground/?example=env_var_reads),
[`deprecated_helpers`](playground/?example=deprecated_helpers),
[`helpers_in_allow`](playground/?example=helpers_in_allow),
[`declaration_order`](playground/?example=declaration_order),
[`audit_annotations`](playground/?example=audit_annotations),
[`same_line_order`](playground/?example=same_line_order), [`rule_exemptions`](playground/?example=rule_exemptions),
and [`require_any`](playground/?example=require_any).
:::

::: checkpoint Ready for Part 6
ShipGuard can now extract structured records, catch duplicates, join across files and positions, exempt waivers,
and verify repository-level presence. Next, we build multi-hop dependency graphs, totals, and recursive lookups!
:::
