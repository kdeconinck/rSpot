# Part 6: Derived Graphs, Transitive Closure & Aggregation

Now ShipGuard unlocks rSpot's deepest capability: turning facts from **four languages** (`.flow`, `.env`, `.owners`,
`.cs`, `.rego`, `.tf`) into aggregated totals, recursively expanded config values, multi-hop joined records,
cycle-safe dependency graphs, and unified cross-language permissions.

In this chapter you will create `policies/graphs.rspot` and add top-level `group`, `derive`, `transitive`, and
`union` rules to `rules.rspot`.

::: playground Compare against the Part 6 checkpoint
Keep building from Part 5, or load **[ShipGuard · Part 6 ↗](playground/?example=shipguard_part_6)** to inspect
the finished graph rules and derived facts live.
:::

## Step 1: Create `policies/graphs.rspot`

First extract the raw facts from each language in *OrderFlow*.

1. Click **`+`** next to **RULE DEFINITIONS** and create `policies/graphs.rspot`.
2. Paste these six sources:

```rspot title="policies/graphs.rspot"
// policies/graphs.rspot — Part 6: group, sum, lookup, resolve, derive, union.

source Pools from "**/*.flow" {
  ignore comments "#"
  fact Backend match "backend" pool:ident "weight" "=" weight:int
  fact Edge match "dep" from:ident "->" to:ident
  fact RouteLink match "route" path:str handler:ident
}

source Vars from "**/*.env" {
  ignore comments "#"
  fact Setting match key:ident "=" val:str {
    raw_value = val.unquote()
    expanded = resolve(raw_value, matching Vars.Setting on (key), raw_value, "${", "}")
  }
}

source Owners from "**/*.owners" {
  fact Service match "service" name:ident "tier" tier:ident
}

source HandlerSource from ProductionCode excluding "**/Generated/**" {
  preset csharp
  fact Handler match "handler" name:ident "service" svc:ident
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
```

**What this step is doing:**

- **`Pools`** extracts `Backend` weights (lines 9–10 of `routes.flow`), `Edge` dependencies (lines 11–13: `A -> B`,
  `B -> C`, `C -> A`), and `RouteLink` entries (line 8: `route "/pay" PayHandler`).
- **`Vars.Setting`** uses **`resolve(...)`** right inside a computed field! Look at `services/orders/prod.env`:
  `proto = "http"` and `endpoint = "${proto}://orders.internal"`. `resolve` recursively replaces `${proto}` with
  `"http"`, producing `"http://orders.internal"`.
  - Default delimiters are `"{"` and `"}"`; here we pass `"${"` and `"}"`.
  - Doubled delimiters (`{{`, `}}`) emit one literal delimiter without re-scanning; unmatched holes stay verbatim.
  - Duplicate keys pick the first fact sorted by `file.path`, `span.start`; cycle-safe with a depth cap of **16**.
- **`Owners`**, **`HandlerSource`**, **`RegoPerm`**, and **`TfPerm`** extract the service tiers and permissions we
  will chain and merge in Step 2.

::: tip Inline cross-fact queries inside computed fields
Besides `resolve(...)`, computed fields on `fact` / `derive` (and `where` on `derive` / top-level `for each`) also
support `exists`, `count(<rel> Source.Fact [on (...)])`, `sum(<rel> Source.Fact [on (...)], <field>)`, and
`lookup(<rel> Source.Fact [on (...)], <field>)` — using `matching ... on (...)` or any positional relation.
:::

## Step 2: Add top-level `group`, `derive`, `transitive` & `union` rules

Now update `rules.rspot` to connect all six sources into five checks:

```rspot title="rules.rspot"
// ShipGuard · Part 6: Derived graphs, transitive closure & aggregation
import "policies/shared.rspot"
import "policies/graphs.rspot"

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

**What this step is doing:**

1. **`POOL_WEIGHT_INVALID`** groups `Pools.Backend` by `pool` and sums `weight`. In `routes.flow`, `60 + 25 = 85`
   (`!= 100`), emitting **one** error anchored on the first fact (`routes.flow@9:1`). `group` also supports
   `count()` and `count(Source.Fact)`.
2. **`INSECURE_EXPANDED_URL`** checks the resolved `expanded` field computed in Step 1, catching
   `'http://orders.internal'` in `services/orders/prod.env@2:1`.
3. **`Graph.RouteHandler` → `Graph.RouteService`** chains **three languages** (`.flow` → `.cs` → `.owners`):
   - `join` pairs `route "/pay" PayHandler` with `handler PayHandler service Billing`.
   - `left join` keeps unmatched routes visible by setting `s.matched` to `false` (right numbers default to `0`,
     strings to `""`).
   - `LEGACY_OR_MISSING_SERVICE` catches `Billing` because `teams.owners` marks it `tier legacy`.
4. **`Pools.Cycles`** runs cycle-safe BFS (`transitive on (to == from) as end max depth 8`), recording the shortest
   hop count in `depth`. Because `A -> B -> C -> A` forms a 3-node loop, every participating edge reaches itself
   at `depth` `3` — emitting three `CIRCULAR_DEP` errors!
5. **`All.Permission`** merges C#, Rego, and Terraform permissions with `union` (all inputs must share the exact same
   non-metadata field names). `group All.Permission by (name) where count() > 1` catches `"orders:write"` declared
   in both `OrdersController.cs@23` and `infra/permissions.tf@1`.

::: note Topological ordering is automatic
`derive` rules and cross-fact computed fields are sorted topologically before evaluation — declaration order does
not matter. Cycles, duplicate outputs, source-name collisions, and existing `depth` field collisions fail loudly at
compile time.
:::

## Step 3: Verify all 7 errors and inspect derived facts

1. Open **Findings** (or run `rspot analyze rules.rspot . --no-cache`). You should see **7 errors** across
   **7 analyzed files**:

| Rule | Location | Result |
| --- | --- | --- |
| `CIRCULAR_DEP` | `services/orders/routes.flow@11:1` | Circular dependency involving 'A' (3 hop(s)). |
| `CIRCULAR_DEP` | `services/orders/routes.flow@12:1` | Circular dependency involving 'B' (3 hop(s)). |
| `CIRCULAR_DEP` | `services/orders/routes.flow@13:1` | Circular dependency involving 'C' (3 hop(s)). |
| `DUPLICATE_PERMISSION` | `infra/permissions.tf@1:1` | `"orders:write"` declared more than once (2 times). |
| `INSECURE_EXPANDED_URL` | `services/orders/prod.env@2:1` | Endpoint `'http://orders.internal'` must use `https://`. |
| `LEGACY_OR_MISSING_SERVICE` | `services/orders/routes.flow@8:1` | Route `'/pay'` targets legacy service `'Billing'`. |
| `POOL_WEIGHT_INVALID` | `services/orders/routes.flow@9:1` | Pool 'orders' weights sum to 85, expected 100. |

2. Open the **Plan** tab to verify topological execution order under **Derive & compute**, then open **Facts** (or
   run `rspot inspect rules.rspot . --fact Graph.RouteService`) to see the materialized 3-source joined records!

::: playground Explore standalone Part 6 examples
Try [`package_quotas`](playground/?example=package_quotas), [`pool_weights`](playground/?example=pool_weights),
[`enrich_endpoints`](playground/?example=enrich_endpoints),
[`expand_placeholders`](playground/?example=expand_placeholders),
[`route_to_service`](playground/?example=route_to_service),
[`missing_handlers`](playground/?example=missing_handlers), [`circular_deps`](playground/?example=circular_deps),
and [`union_permissions`](playground/?example=union_permissions).
:::

::: checkpoint Part 6 complete — ready for Part 7
ShipGuard now catches invalid pool sums, expanded `http://` URLs, legacy 3-language service chains, 3-hop circular
dependencies, and duplicate permissions across C#, Rego, and Terraform. Next, you lock the suite down with inline
tests and walk the **5-stage debugging workflow**.
:::
