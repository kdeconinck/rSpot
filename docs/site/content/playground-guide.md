# Use the playground

Develop a policy with immediate feedback, inspect every stage, and export the same files for the CLI.

**[Open the live playground →](playground/)**

## Find your way around

The left explorer contains **Rule definitions** and **Input files**. The editor shows the selected buffer. The
results pane contains **Findings**, **Plan**, **Tokens**, **Parse tree**, **Facts**, and **Tests**. The top overview
summarizes the most recent execution, workspace findings, selected-file tokens, and inline test results.

Choose an example in the header and click **Load** to replace the workspace. If you have edited work, the playground
asks before replacing it. You can also open any example directly via `?example=<name>` in the URL. The **43 built-in
examples** give each rSpot feature its own focused, real-world scenario, grouped into:

- **Getting started:** API route guardrails (default), imports, companion config files, and your first rule.
- **Scanning code safely:** presets, comment/string ignores and interpolation holes, custom tokens, built-in token
  classes, and `excluding` globs.
- **Matching patterns:** recursive patterns, lookahead/lookbehind, `report`, nested `match`, and flat skip `...`.
- **Checking arguments & text:** balanced list helpers (`all`/`any`/`none`/`item`), scoped `count`/`contains`, string
  helpers, `+`/`-`/`format()`/`{{}}`, comparison operators (`==`, `!=`, `<`, `<=`, `>`, `>=`), boolean operators
  (`!`, `&&`, `||`), and `in`/`not in`.
- **Cross-file checks:** `unique`, `require`/`forbid matching`, positional joins (`within`, `before`, `after`,
  `same line as`, `adjacent to`), `start`/`end` offsets, `unless`, `group ... by` (`count`/`sum`), `per file` facts,
  and `require any`.
- **Dependencies & lookups:** `derive ... join`, `left join`, `union`, `transitive`/`max depth`, cross-fact
  `exists`/`count`/`lookup`, `resolve()`, and `.resolvePath(base)`.
- **Governance & filtering:** inline `spot:ignore` suppressions and severities/`tags`.

The header also includes a quick guide button.

## Edit and run

With **Auto-run** enabled, the active operation reruns after 350 ms without edits. The other result models refresh
as well, so switching to another view shows current data and populated counters. Changing **Target** invalidates
file-specific views and triggers a background refresh even when Auto-run is disabled. The run button label changes
with the active view (**Run analysis**, **Inspect plan**, **Tokenize file**, **Parse file**, **Inspect facts**, or
**Run tests**); clicking it or pressing **Ctrl / Cmd + Enter** explicitly reruns the active operation and refreshes
invalidated views. Disable Auto-run when you want to make several edits before running.

Findings and Facts cover all input files. Plan uses the definition suite. Tokens and Parse tree use the selected
**Target** file. Tests uses the rule suite's inline fixtures. An `!` counter indicates an operation error; open that
view for the current details.

## Use the debugger views

| View | Read it for | Useful action |
| --- | --- | --- |
| Findings | Severity, rule ID, location, message, and explanation. | Toggle **Suppressed** for `spot:ignore` hits. |
| Plan | Execution phases, dependencies, and step reasons. | Check topological order for `derive` and fields. |
| Tokens | Definitions, tokens, unknown spans, and ignored spans. | Check the first unexpected recognition boundary. |
| Parse tree | `forbid` and `fact` matches, captures, and `where` outcomes. | Expand token steps and wildcard skips. |
| Facts | Extracted/derived records, cross-fact fields, and traces. | Select a card to inspect typed fields. |
| Tests | Single-file and multi-file expectations. | Fix the smallest failing case before expanding the suite. |

Plan, Parse tree, and Facts offer visual and JSON modes. A fact connector shows which source plan owns the record; it
is not a cross-record relationship graph. Text and severity filters affect the visual display (search filtering is
disabled in JSON mode for Plan, Parse tree, and Facts). **Copy current JSON results** copies the full engine response,
independent of filters.

Follow [the debugger lab](debugger.md) for a guided sequence with known inputs and checkpoints.

## Work with multiple files

Use **+** to add input files. Folders in the explorer are collapsible. Paths are virtual and determine which source
globs match; the explorer trims whitespace and rejects empty segments, `.`, `..`, and `:*?"<>|` or control
characters. Rename or delete inputs and additional `.rspot` definitions with the toolbar (**Rename** and **Delete**
are hidden and disabled on `rules.rspot`). Findings and cross-file joins operate on the whole supplied input
workspace.

Use **+** beside Rule definitions (or in the editor tab bar) to add a `.rspot` file. New definitions are explicitly
imported by the fixed `rules.rspot` entry. **Import .rspot files…** imports several files (up to 16 MiB total,
strict UTF-8, rejecting duplicate filenames in the batch): a supplied `rules.rspot` replaces only the entry file
text while preserving existing additional definitions (unless a path collides); otherwise the new definitions are
linked from the existing entry automatically. Renaming or deleting an imported file requires updating its import
statements. Ordinary file pickers do not retain parent directories; use ZIP import for nested rule paths.

## Save and move to the CLI

**Export ZIP** saves `rspot-workspace.zip` with the entry, additional rule definitions at their relative paths, and
input files under `files/`. **Import** validates an archive before replacing the workspace. Existing single-rule
exports remain compatible.

After extracting an export, run:

```sh
rspot test rules.rspot
rspot analyze rules.rspot files --show-snippets
```

The `files/` folder becomes the analysis root, so input paths match the virtual paths used in the playground.
Workspaces live in memory. Export before closing or reloading; there is no automatic project persistence.

Imports support stored and deflated UTF-8 ZIP entries, with up to 99 additional definition or input files (directory
entries also count toward the 100-entry total) and a 16 MiB limit on both archive size and expanded content.
ZIP64, encryption, and split archives are unsupported.
Deflated imports need a browser with `DecompressionStream("deflate-raw")`.

## Make the workspace comfortable

Switch light/dark theme in the header. Drag the divider to resize editor and results, or focus it and use arrow
keys (5% step), **Home** (25%), or **End** (75%). Expand the results pane for larger reports. Editors prefer
**Liga Comic Mono** if installed and use an 18px line height. **Tab / Shift + Tab** indents or outdents; **Escape**
leaves the editor.

The hosted application downloads its static assets once per page load. Analysis runs in a local Web Worker, with a
main-thread fallback where workers are unavailable. For a fully local copy, follow the
[offline build instructions](installation.md#try-the-browser-first).
