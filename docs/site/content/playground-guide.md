# Use the playground

Develop a policy with immediate feedback, inspect every stage, and export the exact same workspace to the CLI.
Everything runs locally in WebAssembly — no backend service, no uploads.

**[Open the live playground →](playground/)**

## Find your way around

The left explorer holds **Rule definitions** and **Input files**. The center editor shows the active buffer. The
right pane contains six live views: **Findings**, **Plan**, **Tokens**, **Parse tree**, **Facts**, and **Tests**.
The top overview tracks execution time, findings, target tokens, and passing inline tests.

Choose any of the **20 curated workspaces** in the Playground header (**ShipGuard Tutorial**, **Debugger Lab**, and
**Learn by scenario**), or jump straight to any of the **68 total built-in examples** via `?example=<name>`:

| Example | Category | Open live |
| --- | --- | --- |
| ShipGuard starting point | ShipGuard Tutorial | [`shipguard_start`](playground/?example=shipguard_start) |
| Part 1: Suites & sources | ShipGuard Tutorial | [`shipguard_part_1`](playground/?example=shipguard_part_1) |
| Part 2: Lexical surface | ShipGuard Tutorial | [`shipguard_part_2`](playground/?example=shipguard_part_2) |
| Part 3: Patterns & auto-fixes | ShipGuard Tutorial | [`shipguard_part_3`](playground/?example=shipguard_part_3) |
| Part 4: Expressions & helpers | ShipGuard Tutorial | [`shipguard_part_4`](playground/?example=shipguard_part_4) |
| Part 5: Facts & joins | ShipGuard Tutorial | [`shipguard_part_5`](playground/?example=shipguard_part_5) |
| Part 6: Graphs & aggregation | ShipGuard Tutorial | [`shipguard_part_6`](playground/?example=shipguard_part_6) |
| Part 7: Testing & debugging | ShipGuard Tutorial | [`shipguard_part_7`](playground/?example=shipguard_part_7) |
| Part 8: Complete suite | ShipGuard Tutorial | [`shipguard_part_8`](playground/?example=shipguard_part_8) |
| Part 9: Ordering detection | ShipGuard Tutorial | [`shipguard_part_9`](playground/?example=shipguard_part_9) |
| Part 10: Swaps, before & after | ShipGuard Tutorial | [`shipguard_part_10`](playground/?example=shipguard_part_10) |
| Part 11: Indentation & tests | ShipGuard Tutorial | [`shipguard_part_11`](playground/?example=shipguard_part_11) |
| Debugger Lab starting point | Debugger Lab | [`debugger_start`](playground/?example=debugger_start) |
| Step 1: Lexical surface | Debugger Lab | [`debugger_step_1`](playground/?example=debugger_step_1) |
| Step 2: Forbidden pattern | Debugger Lab | [`debugger_step_2`](playground/?example=debugger_step_2) |
| Step 3: Structured facts | Debugger Lab | [`debugger_step_3`](playground/?example=debugger_step_3) |
| Step 4: Rules & inline tests | Debugger Lab | [`debugger_step_4`](playground/?example=debugger_step_4) |
| Policies for C# | Learn by scenario | [`scenario_csharp`](playground/?example=scenario_csharp) |
| Custom DSL checks | Learn by scenario | [`scenario_custom_dsl`](playground/?example=scenario_custom_dsl) |
| Configuration contracts | Learn by scenario | [`scenario_config`](playground/?example=scenario_config) |
| API route guardrails | Getting started | [`routes`](playground/?example=routes) |
| Modular imports | Getting started | [`modular`](playground/?example=modular) |
| Companion config files | Getting started | [`config`](playground/?example=config) |
| First TODO rule | Getting started | [`todo`](playground/?example=todo) |
| Bundled presets | Scanning safely | [`presets`](playground/?example=presets) |
| Strings & interpolation | Scanning safely | [`ignore_strings`](playground/?example=ignore_strings) |
| Custom hex tokens | Scanning safely | [`hex_secrets`](playground/?example=hex_secrets) |
| Built-in token classes | Scanning safely | [`timeout_limits`](playground/?example=timeout_limits) |
| Global & rule exclusions | Scanning safely | [`exclude_generated`](playground/?example=exclude_generated) |
| Reusable file sets | Scanning safely | [`file_sets`](playground/?example=file_sets) |
| Named expressions (`define`) | Scanning safely | [`named_expressions`](playground/?example=named_expressions) |
| Nested & recursive calls | Matching patterns | [`nested_calls`](playground/?example=nested_calls) |
| Lookahead & lookbehind | Matching patterns | [`unclosed_files`](playground/?example=unclosed_files) |
| Pinpoint `report` capture | Matching patterns | [`highlight_offender`](playground/?example=highlight_offender) |
| Nested `match` | Matching patterns | [`empty_justifications`](playground/?example=empty_justifications) |
| Flat skip `...` | Matching patterns | [`shell_true`](playground/?example=shell_true) |
| Balanced-list quantifiers | Expressions | [`method_parameters`](playground/?example=method_parameters) |
| Async & scoped `count` | Expressions | [`async_without_await`](playground/?example=async_without_await) |
| String helper methods | Expressions | [`endpoint_naming`](playground/?example=endpoint_naming) |
| `+`, `format()`, `{{}}` | Expressions | [`route_labels`](playground/?example=route_labels) |
| Checked integer `+` / `-` | Expressions | [`block_length`](playground/?example=block_length) |
| Comparison operators | Expressions | [`comparisons`](playground/?example=comparisons) |
| Boolean operators | Expressions | [`booleans`](playground/?example=booleans) |
| `in` / `not in` sets | Expressions | [`allowed_regions`](playground/?example=allowed_regions) |
| Duplicate detection (`unique`) | Cross-file | [`duplicate_rules`](playground/?example=duplicate_rules) |
| Unused imports (`require`) | Cross-file | [`unused_imports`](playground/?example=unused_imports) |
| Non-key message fields | Cross-file | [`env_var_reads`](playground/?example=env_var_reads) |
| Central denylist (`forbid`) | Cross-file | [`deprecated_helpers`](playground/?example=deprecated_helpers) |
| Containment (`within`) | Cross-file | [`helpers_in_allow`](playground/?example=helpers_in_allow) |
| Order (`before` / `after`) | Cross-file | [`declaration_order`](playground/?example=declaration_order) |
| `same line as` / `adjacent to` | Cross-file | [`audit_annotations`](playground/?example=audit_annotations) |
| Numeric `start` / `end` | Cross-file | [`same_line_order`](playground/?example=same_line_order) |
| Waivers (`unless`) | Cross-file | [`rule_exemptions`](playground/?example=rule_exemptions) |
| Group quotas (`count`) | Cross-file | [`package_quotas`](playground/?example=package_quotas) |
| Group & peer totals (`sum`) | Cross-file | [`pool_weights`](playground/?example=pool_weights) |
| `per file` facts | Cross-file | [`per_file_facts`](playground/?example=per_file_facts) |
| Repository presence | Cross-file | [`require_any`](playground/?example=require_any) |
| Chained `derive ... join` | Graphs | [`route_to_service`](playground/?example=route_to_service) |
| Outer `derive ... left join` | Graphs | [`missing_handlers`](playground/?example=missing_handlers) |
| Cycles (`transitive`) | Graphs | [`circular_deps`](playground/?example=circular_deps) |
| Multi-language `union` | Graphs | [`union_permissions`](playground/?example=union_permissions) |
| `exists` / `count` / `lookup` | Graphs | [`enrich_endpoints`](playground/?example=enrich_endpoints) |
| Recursive `resolve()` | Graphs | [`expand_placeholders`](playground/?example=expand_placeholders) |
| Relative `.resolvePath()` | Graphs | [`resolve_path`](playground/?example=resolve_path) |
| Inline `spot:ignore` | Governance | [`inline_suppressions`](playground/?example=inline_suppressions) |
| Severities & `tags` | Governance | [`rule_tags`](playground/?example=rule_tags) |
| C# duplicate routes | Showcase | [`csharp_duplicate_routes`](playground/?example=csharp_duplicate_routes) |
| C# + OPA Rego routes | Showcase | [`csharp_opa_routes`](playground/?example=csharp_opa_routes) |

## Edit and run

- With **Auto-run** on, the active operation reruns 350 ms after typing stops and refreshes sibling counters.
- Press **Ctrl / Cmd + Enter** (or click the run button) to force an immediate run.
- Switching **Target** refreshes file-specific views (**Tokens** and **Parse tree**) even when Auto-run is off.
- An `!` badge indicates a compile or evaluation error — open that tab for the exact span.

## Use the six debugger views

| View | What it shows | Helpful tip |
| --- | --- | --- |
| **Findings** | Severity, rule ID, location, message, `why` | Toggle **Suppressed** for `spot:ignore` hits. |
| **Plan** | Phases, `define` expansions, topological order | Switch between **Visual** and **JSON** modes. |
| **Tokens** | Definitions, tokens, unknown & ignored spans | Spot the first unexpected non-whitespace gap. |
| **Parse tree** | `forbid` and `fact` matches, captures, `where` | Click any span to highlight it in the editor. |
| **Facts** | Records, cross-fact fields, traces | Click any card to inspect fields & metadata. |
| **Tests** | Single-file and multi-file inline tests | Fix the smallest failing test first. |

**Copy current JSON results** copies the full engine response regardless of search or severity filters.

## Work with multiple files

- Click **+** under **Input files** to add virtual files. Folders collapse cleanly and paths determine glob matches.
- Click **+** under **Rule definitions** to add `.rspot` modules imported explicitly by the fixed `rules.rspot` entry.
- **Import .rspot files…** accepts multiple UTF-8 files (up to 16 MiB total).
- Renaming or deleting an imported `.rspot` file does **not** rewrite `import` statements automatically — update
  them yourself.

## Save and move to the CLI

Click **Export ZIP** to download `rspot-workspace.zip` with `rules.rspot`, additional rule files at their relative
paths, and input files under `files/`. After extracting:

```sh
rspot test rules.rspot
rspot analyze rules.rspot files --show-snippets
```

::: note In-memory storage & ZIP limits
Workspaces stay in memory only — export a ZIP before closing or reloading. Imports support stored and deflated UTF-8
ZIPs up to 100 total entries (including directories) and 16 MiB archive / expanded size. ZIP64, encryption, and split
archives are unsupported.
:::

## Keyboard & layout tips

- Toggle light/dark theme in the header.
- Drag the pane divider (or focus it and use arrow keys, **Home** 25%, **End** 75%).
- **Tab / Shift + Tab** indents or outdents; **Escape** leaves the editor.
- Analysis runs inside a local Web Worker (with main-thread fallback). For an offline local bundle, see
  [try the browser first](installation.md#try-the-browser-first).
