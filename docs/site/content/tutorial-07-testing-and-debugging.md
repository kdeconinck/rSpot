# Part 7: Testing, Debugging & Playground Workflow

A policy suite without tests breaks silently the next time someone tweaks a pattern or lexical rule. In this
chapter you will create `policies/tests.rspot` using **every inline test form**, run the suite, walk the
**5-stage debugging workflow**, and export your workspace to the local CLI.

::: playground Compare against the Part 7 checkpoint
Keep building in your workspace, or load **[ShipGuard · Part 7 ↗](playground/?example=shipguard_part_7)** to run
all 5 inline tests directly in the **Tests** tab.
:::

## Step 1: Create `policies/tests.rspot`

Tests live right alongside rules — or in a dedicated file that imports the rules it tests. Triple-quoted
`"""..."""` snippets are **automatically dedented**, and `at <line>` is 1-based relative to the dedented text.

1. Click **`+`** next to **RULE DEFINITIONS** and create `policies/tests.rspot`.
2. Paste these five tests covering **every** inline test form:

```rspot title="policies/tests.rspot"
// policies/tests.rspot — Part 7: Single-file, clean, multi-file, repo & fix tests.
import "lexical.rspot"
import "facts.rspot"

test "Replaces DateTime.Now with UtcNow." on OrdersCSharp """
  var d = DateTime.Now;
""" expect NO_LOCAL_NOW at 1 fix """
  var d = DateTime.UtcNow;
"""

test "Ignores DateTime.Now inside comment." on OrdersCSharp """
  // DateTime.Now
""" expect none

test "Flags hardcoded hex key in Python." on Secrets """
  api_key = 0xdeadbeef12
""" expect HARDCODED_HEX_KEY at 1

test "Flags duplicate Rego rule in same directory." {
  file "LICENSE" = """ok""";
  file "rego/authz/a.rego" = """rule dup { }""";
  file "rego/authz/b.rego" = """rule dup { }""";
  expect DUPLICATE_RULE at 1
}

test "Reports missing LICENSE file." {
  file "README.md" = """# OrderFlow""";
  expect MISSING_LICENSE
}
```

**What each test is doing:**

| Test | Form | Why it matters |
| --- | --- | --- |
| `Replaces DateTime.Now with UtcNow.` | Auto-fix (`expect ... at N fix`) | Asserts line **and** exact rewritten code |
| `Ignores DateTime.Now inside comment.` | Clean (`expect none`) | Regression guard for `ignore comments` |
| `Flags hardcoded hex key in Python.` | Single-source (`on Secrets`) | Confirms custom `token hex_key` matches |
| `Flags duplicate Rego rule in same directory.` | Multi-file (`{ file ... }`) | Exercises `unique` across two files |
| `Reports missing LICENSE file.` | Repo-level (`expect RULE`) | No `at <line>` (`require any` is unlocated) |

Notice why the fourth test includes `file "LICENSE" = """ok""";` — without it, `MISSING_LICENSE` would also fire,
and `expect DUPLICATE_RULE at 1` asserts **exactly one** diagnostic in total!

::: warning Remember the single-expectation rule
Every `expect RULE at <line>` asserts **exactly one** diagnostic across the entire snippet — any extra finding
fails the test. `fix` cannot be combined with `expect none`. Aim for five small tests per rule: smallest violation,
smallest clean case, comment/string decoy, nested/adjacent scope, and cross-file/glob case.
:::

## Step 2: Import `policies/tests.rspot` and run the suite

Note that `policies/tests.rspot` imports `lexical.rspot` and `facts.rspot` directly. Because rSpot loads each
canonical file **once**, importing `policies/tests.rspot` in `rules.rspot` never duplicates rules or tests.

```rspot title="rules.rspot"
// ShipGuard · Part 7: Testing, debugging & playground workflow
import "policies/shared.rspot"
import "policies/lexical.rspot"
import "policies/facts.rspot"
import "policies/tests.rspot"
```

(Include the top-level joins from Part 5 in `rules.rspot` so `MISSING_LICENSE` is in scope for the fifth test —
Part 8 assembles every module and top-level rule together.)

1. In the Playground, open the **Tests** tab.
2. Locally, run:

```sh
rspot test rules.rspot
```

You should see:

```text
[PASS]: Replaces DateTime.Now with UtcNow.
[PASS]: Ignores DateTime.Now inside comment.
[PASS]: Flags hardcoded hex key in Python.
[PASS]: Flags duplicate Rego rule in same directory.
[PASS]: Reports missing LICENSE file.

Tests: 5 passed, 0 failed
```

A failed expectation or evaluation error prints the exact failing test name and exits `1`.

## Step 3: Practice the 5-stage debugging workflow

Whenever a rule surprises you, stop guessing and check the **earliest** stage that can explain the mismatch:

::: pipeline
- Plan | Load order, expansions, topo sort | `rspot plan`
- Tokenize | Visible, unknown & ignored spans | `rspot tokenize`
- Parse | Pattern trees, captures, `where` | `rspot parse`
- Inspect | Facts, cross-fact fields, traces | `rspot inspect`
- Test | Reproduce in minimal fixture | `rspot test`
:::

| Symptom | First command / tab | What to look for |
| --- | --- | --- |
| Rule never fires | **Tokens** + **Ignored** (`--show-ignored`) | Check glob match and ignored comment/string spans. |
| Pattern stops early | **Tokens** (`rspot tokenize`) | First unexpected non-whitespace unknown gap. |
| Wrong lines highlighted | **Parse tree** (`rspot parse`) | Outer span vs `report` capture; flat `...` spillover. |
| `for each` / `join` empty | **Facts** (`rspot inspect`) | Fact records, quotes, `--fact Source.Fact` filter. |
| Derived order looks wrong | **Plan** (`rspot plan --verbose`) | Topological dependencies and `expanded:` lines. |

::: tip `rspot inspect` adapts to file vs directory
Pass a single file to inspect captured and local computed fields. Pass a directory to also evaluate cross-fact
fields, `derive` / `transitive` / `union` sets, `unique` buckets, `group` traces, and `join` traces. Add
`--fact Source.Fact` to focus on one fact type.
:::

## Step 4: Round-trip between the Playground and CLI

You can build and debug everything in the **[rSpot Playground](playground/)** with zero installation:

- **17 guided workspaces** in the header picker (ShipGuard Tutorial, Debugger Lab, and Learn by scenario).
- **Six result tabs:** **Findings**, **Plan**, **Tokens**, **Parse tree**, **Facts**, and **Tests** — with
  **Visual** and **JSON** modes on **Plan**, **Parse tree**, and **Facts**.
- **Auto-run** updates after 350 ms; press **Ctrl / Cmd + Enter** to force a run immediately.
- Click **Export ZIP** in the top bar to download `rspot-workspace.zip` with `rules.rspot`, all `policies/*.rspot`
  modules, and the `files/` tree, then extract and run:

```sh
rspot test rules.rspot
rspot analyze rules.rspot files --show-snippets
```

::: note Workspaces stay in memory
Nothing is uploaded to any server, and nothing persists across reloads. Click **Export ZIP** before closing your
browser tab!
:::

::: checkpoint Part 7 complete — ready for Part 8
All **5 inline tests** pass and you know how to diagnose any rule across all 5 debugging stages. In Part 8, you
assemble the **complete ShipGuard suite** and roll it out with suppressions, tags, baselines, all 5 report formats,
CI, and WebAssembly!
:::
