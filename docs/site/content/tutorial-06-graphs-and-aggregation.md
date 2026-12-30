# Part 6: Derived Graphs, Transitive Closure & Aggregation

Now for rSpot's superpower: turning raw extracted facts into **queried, joined, aggregated, and reachability-checked
graphs** across your entire polyglot repository.

::: playground Open Part 6 in the Playground
Load **[ShipGuard · Part 6 ↗](playground/?example=shipguard_part_6)** to inspect `group`/`sum`, `resolve()`,
`derive ... join`/`left join`, `transitive` cycles, and `union` live on *OrderFlow*.
:::

## Aggregate buckets with `group ... by (...)`

Place `group` rules outside `source` blocks to group facts by a composite key tuple. Each violating group emits
**one** diagnostic anchored on its first fact (ordered by `file.path`, then `span.start`):

- **`count()`** — number of target facts in the group.
- **`count(Source.Fact)`** — number of matching facts from another fact set sharing the same `by (...)` keys.
- **`sum(<field>)`** — checked integer total of `<field>` across target facts in the group.

```rspot
source Pools from "**/*.flow" {
  ignore comments "#"
  fact Backend match "backend" pool:ident "weight" "=" weight:int
}

error POOL_WEIGHT_INVALID
  group Pools.Backend by (pool)
  where sum(weight) != 100
  message "Pool '{pool}' weights sum to {sum(weight)}, expected 100."

test "Flags backend pool whose weights do not sum to 100." {
  file "pools.flow" = """
    backend orders weight = 60
    backend orders weight = 25
  """;
  expect POOL_WEIGHT_INVALID at 1
}

test "Allows pool summing to 100." {
  file "pools.flow" = """
    backend orders weight = 70
    backend orders weight = 30
  """;
  expect none
}
```

`group` requires a `where` clause. Templates can use key fields, representative metadata (`file.*`, `line`,
`end_line`, `span`), `{count}` (when no key is named `count`), `{count()}`, `{count(Source.Fact)}`, and any
`{sum(<field>)}` used in `where`.

## Inline cross-fact queries: `exists`, `count`, `sum`, `lookup`

Computed fields on `fact` and `derive` rules (and `where` on `derive` and top-level `for each`) can query other
facts directly using `matching ... on (...)` or any positional relation (`within`, `before`, `after`,
`same line as`, `adjacent to`):

- **`exists <rel> Source.Fact [on (...)]`** → boolean
- **`count(<rel> Source.Fact [on (...)])`** → integer count
- **`sum(<rel> Source.Fact [on (...)], <field>)`** → checked integer total (excludes self on same `Source.Fact`)
- **`lookup(<rel> Source.Fact [on (...)], <field>)`** → first match (`innermost` for `within`, nearest for
  `before`/`after`, else sorted by `file.path`, `span.start`; unmatched returns `0` for `line`/`end_line`/`start`/
  `end` and `""` otherwise)

```rspot
source EnrichFlow from "**/*.flow" {
  ignore comments "#"
  fact Route match "route" verb:ident path:str handler:ident {
    owner = lookup(matching Owners.Entry on (handler == name), team)
    has_doc = exists matching Owners.Doc on (verb, path)
  }
}

source Owners from "**/*.owners" {
  ignore comments "#"
  fact Entry match "handler" name:ident "team" "=" team:str
  fact Doc match "doc" verb:ident path:str
}

warn UNOWNED_ROUTE
  for each r in EnrichFlow.Route
  where r.owner == ""
  message "Route '{r.verb} {r.path.unquote()}' has no owning team."

test "Flags route with missing owner." {
  file "routes.flow" = """
    route GET "/orders" GetOrders
  """;
  expect UNOWNED_ROUTE at 1
}

test "Passes when owner exists." {
  file "routes.flow" = """
    route GET "/orders" GetOrders
  """;
  file "teams.owners" = """
    handler GetOrders team = "commerce"
  """;
  expect none
}
```

## Recursively expand config placeholders with `resolve(...)`

Config files often contain chained placeholders like `${base_url}/api` where `base_url = https://${env}.acme.dev`.
`resolve(text, matching Source.Fact on (key), value[, open, close])` expands them recursively:

- Default delimiters are `"{"` and `"}"`; optional `open` / `close` must be non-empty string literals.
- Outside a hole, doubled delimiters (`{{`, `}}`) emit one literal delimiter without re-scanning.
- Empty and unmatched holes stay verbatim (preserving route params like `{id}`).
- Duplicate keys pick the first fact sorted by `file.path`, then `span.start` (excluding self).
- **Cycle-safe** with a hard recursion depth cap of **16**.

```rspot
source Vars from "**/*.env" {
  ignore comments "#"
  fact Setting match key:ident "=" val:str {
    raw_value = val.unquote()
    expanded = resolve(raw_value, matching Vars.Setting on (key), raw_value, "${", "}")
  }
}

error INSECURE_EXPANDED_URL
  for each s in Vars.Setting
  where s.key == "endpoint" && s.expanded.startsWith("http://")
  message "Resolved endpoint '{s.expanded}' must use https://."

test "Flags insecure URL after recursive expansion." {
  file "prod.env" = """
    proto = "http"
    endpoint = "${proto}://orders.internal"
  """;
  expect INSECURE_EXPANDED_URL at 2
}
```

## Chain 3+ sources with `derive ... join` & `left join`

When you want to materialize reusable joined records — or keep unmatched left rows visible — use `derive`:

- **`join`** emits one row per matching `(left, right)` pair (1-to-many and many-to-many supported).
- **`left join`** also keeps unmatched left rows, setting `<alias>.matched` to `false` (right `line`/`end_line`/
  `start`/`end` default to `0`; all other fields default to `""`).
- `as <alias>` prefixes right fields (default `right`; alias `file` is rejected to protect implicit metadata).
- `on (...)` accepts shorthand `key` or `left_key == right_key` pairs, including dotted names.
- Derived facts feed downstream `derive`, `require`/`forbid`, `unless`, `group`, and top-level `for each` rules!

```rspot
source Routes from "**/*.flow" {
  fact Route match "route" path:str handler:ident
}

source Handlers from "**/*.cs" {
  preset csharp
  fact Handler match "handler" name:ident "service" svc:ident
}

source Services from "**/*.owners" {
  fact Service match "service" name:ident "tier" tier:ident
}

derive Graph.RouteHandler from Routes.Route
  join Handlers.Handler as h on (handler == name) {
    service = h.svc
  }

derive Graph.RouteService from Graph.RouteHandler
  left join Services.Service as s on (service == name)

error MISSING_SERVICE_OWNER
  for each r in Graph.RouteService
  where !r.s.matched || r.s.tier == "legacy"
  message "Route '{r.path.unquote()}' targets missing or legacy service '{r.service}'."

test "Flags route whose service is missing." {
  file "r.flow" = """route "/pay" PayHandler""";
  file "h.cs" = """handler PayHandler service Billing""";
  expect MISSING_SERVICE_OWNER at 1
}

test "Passes for active service chain." {
  file "r.flow" = """route "/pay" PayHandler""";
  file "h.cs" = """handler PayHandler service Billing""";
  file "s.owners" = """service Billing tier core""";
  expect none
}
```

## Detect cycles & layer leaks with `transitive`

`derive ... transitive` runs cycle-safe BFS from every starting edge, recording the shortest hop count in `depth`:

- Accepts `transitive on (<keys>) [as <alias>]` or `transitive [as <alias>] on (<keys>)` (default alias `right`).
- Optional `max depth <N>` (`>= 1`, placed before `where` / `{`) bounds traversal depth.
- Deduplicates reached target keys so cycles terminate cleanly and diamonds emit one shortest-depth row.
- `where` filters **emitted** rows without halting intermediate traversal.

```rspot
source Deps from "**/*.flow" {
  ignore comments "#"
  fact Edge match "dep" from:ident "->" to:ident
}

derive Deps.Cycles from Deps.Edge
  transitive on (to == from) as end
  max depth 8
  where from == end.to

error CIRCULAR_DEP
  for each c in Deps.Cycles
  message "Circular dependency involving '{c.from}' ({c.depth} hop(s))."

test "Detects dependency cycle reaching back to self." {
  file "deps.flow" = """
    dep A -> A
  """;
  expect CIRCULAR_DEP at 1
}

test "Allows acyclic chain." {
  file "deps.flow" = """
    dep A -> B
    dep B -> C
  """;
  expect none
}
```

In a multi-node cycle such as `A -> B -> C -> A`, every participating edge reaches itself and emits its own
`CIRCULAR_DEP` finding with `depth` `3`.

## Merge multi-language facts with `union`

*OrderFlow* declares permissions in C#, Rego, and Terraform. Merge them into a single `All.Permission` fact set with
`union` so one rule checks every language identically:

```rspot
source CSharpPerm from "**/*.cs" {
  preset csharp
  fact Permission match "perm" name:str
}

source RegoPerm from "**/*.rego" {
  ignore comments "#"
  fact Permission match "perm" name:str
}

source TfPerm from "**/*.tf" {
  ignore comments "#"
  fact Permission match "perm" name:str
}

derive All.Permission from CSharpPerm.Permission
  union RegoPerm.Permission
  union TfPerm.Permission

error DUPLICATE_PERMISSION
  group All.Permission by (name)
  where count() > 1
  message "Permission '{name}' is declared more than once ({count} times)."

test "Flags permission duplicated across C# and Terraform." {
  file "a.cs" = """perm "orders:write" """;
  file "b.tf" = """perm "orders:write" """;
  expect DUPLICATE_PERMISSION at 1
}
```

`union` emits every input fact without deduplication, requires every input to have the **exact same non-metadata
field names**, and supports optional `where` and `{ field = expr }` just like other derives. Combine it with
`group ... by (...)` and `where count() > 1` to catch duplicates across languages.

::: note Topological ordering is automatic
`derive` rules and cross-fact computed fields are sorted topologically before lowering and evaluation. Declaration
order does not matter; cycles, duplicate outputs, source-name collisions, and existing `depth` field collisions fail
at compile time.
:::

::: playground Try Part 6 concepts live
Explore [`package_quotas`](playground/?example=package_quotas), [`pool_weights`](playground/?example=pool_weights),
[`enrich_endpoints`](playground/?example=enrich_endpoints),
[`expand_placeholders`](playground/?example=expand_placeholders),
[`route_to_service`](playground/?example=route_to_service),
[`missing_handlers`](playground/?example=missing_handlers), [`circular_deps`](playground/?example=circular_deps),
and [`union_permissions`](playground/?example=union_permissions).
:::

::: checkpoint Ready for Part 7
ShipGuard now computes bucket sums, inline cross-fact lookups, recursive placeholder expansions, multi-source joins,
cycle-safe transitive reachability, and cross-language unions. Next, we lock it down with inline tests, the 5-stage
debugger, and the playground!
:::
