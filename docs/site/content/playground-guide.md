# Use the playground

Develop a policy with immediate feedback, inspect every stage, and export the same files for the CLI.

**[Open the live playground →](playground/)**

## Find your way around

The left explorer contains **Rule definitions** and **Input files**. The editor shows the selected buffer. The
results pane contains **Findings**, **Tokens**, **Parse tree**, **Facts**, and **Tests**. The top overview summarizes
the most recent execution, workspace findings, selected-file tokens, and inline test results.

Choose an example in the header and click **Load** to replace the workspace. If you have edited work, the playground
asks before replacing it. The API route example demonstrates a realistic multi-file policy. The **Multi-file rule
suite** example shows imported definitions and tests.

## Edit and run

With **Auto-run** enabled, the active operation reruns after 350 ms without edits. The other result models refresh
as well, so switching to another view shows current data and populated counters. Changing the target invalidates
file-specific views. **Run** or **Ctrl / Cmd + Enter** explicitly reruns the active operation and refreshes invalidated
views. Disable Auto-run when you want to make several edits before running.

Findings covers all input files. Tokens, Parse tree, and Facts use the selected **Target** file. Tests uses the rule
suite's inline fixtures. An `!` counter indicates an operation error; open that view for the current details.

## Use the debugger views

| View | Read it for | Useful action |
| --- | --- | --- |
| Findings | Severity, rule ID, location, message, and explanation. | Click a location to open its input span. |
| Tokens | Definitions, tokens, and unknown spans. | Check the first unexpected recognition boundary. |
| Parse tree | Matches and captures from `forbid` rules. | Expand token steps and wildcard skips. |
| Facts | Extracted records, computed values, and metadata. | Select a card to inspect typed fields. |
| Tests | Single-file and multi-file expectations. | Fix the smallest failing case before expanding the suite. |

Parse tree and Facts offer visual and JSON modes. A fact connector shows which source plan owns the record; it is
not a cross-record relationship graph. Text and severity filters affect the visual display. **Copy current JSON
results** copies the full engine response, independent of filters.

Follow [the debugger lab](debugger.md) for a guided sequence with known inputs and checkpoints.

## Work with multiple files

Use **+** to add input files. Paths are virtual and determine which source globs match. Rename or delete inputs
with the source toolbar. Findings and cross-file joins operate on the whole supplied input workspace.

Use **+** beside Rule definitions to add a `.rspot` file. New definitions are explicitly imported by the fixed
`rules.rspot` entry. **Import .rspot files…** imports several files: a supplied `rules.rspot` replaces the entry;
otherwise the new definitions are linked from the existing entry automatically. Renaming or deleting an imported
file requires updating its import statements. Ordinary file pickers do not retain parent directories; use ZIP
import for nested rule paths.

## Save and move to the CLI

**Export ZIP** saves the entry, additional rule definitions at their relative paths, and input files under `files/`.
**Import ZIP** validates an archive before replacing the workspace. Existing single-rule exports remain compatible.

After extracting an export, run:

```sh
rspot test rules.rspot
rspot analyze rules.rspot files --show-snippets
```

The `files/` folder becomes the analysis root, so input paths match the virtual paths used in the playground.
Workspaces live in memory. Export before closing or reloading; there is no automatic project persistence.

Imports support stored and deflated UTF-8 ZIP entries, with up to 99 additional definition or input files and a
16 MiB workspace limit including archive overhead. ZIP64, encryption, and split archives are unsupported.
Deflated imports need a browser with `DecompressionStream("deflate-raw")`.

## Make the workspace comfortable

Switch light/dark theme in the header. Drag the divider to resize editor and results, or focus it and use arrow
keys. Expand the results pane for larger reports. Editors prefer **Liga Comic Mono** if installed and use an 18px
line height. **Tab / Shift + Tab** indents or outdents; **Escape** leaves the editor.

The hosted application downloads its static assets once per page load. Analysis runs in a local Web Worker, with a
main-thread fallback where workers are unavailable. For a fully local copy, follow the
[offline build instructions](installation.md#try-the-browser-first).
