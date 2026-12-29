# Offline browser playground

Build from `app/` with Rust (the `wasm32-unknown-unknown` target) and Python 3:

```sh
cargo build -p rspot-wasm --target wasm32-unknown-unknown --release
python3 playground/build.py
```

Open `playground/dist/index.html` directly in a modern browser. No HTTP server, package installation, network,
or backend is needed. The generated `dist/` folder (`index.html`, `style.css`, `favicon.svg`, and `playground.js`)
can also be hosted on any static host or copied to another computer. The build validates the WASM 1.0 magic bytes
and embeds WASM and worker code in `playground.js` as a classic script so `file://` works without fetching assets or
loading modules. Pass a different WASM path to `build.py` if using a custom Cargo target directory.

The workbench opens with **API route guardrails**: missing documentation tags and duplicate registrations across
modules. Choose another example in the header, grouped into:

- **Getting started:** **API route guardrails**, **Multi-file rule suite**, **Cross-file configuration**, and
  **Your first rule**.
- **Language & pattern showcases:** **C# code quality & suppressions** (`preset csharp`, `excluding`, `report`,
  `brackets`, `int`, balanced-group `all`/`any`/`none`/`item`/`item_count`, scoped `count`, `tags`, `spot:ignore`),
  **Python security & custom tokens** (`preset python`, custom `token`, lookahead/lookbehind, recursive `pattern`,
  `newline`, flat skip `...`, `+`, `format()`, `{{}}`), and **JSON config & placeholder resolution** (`preset json`,
  nested `match`, `exists`/`count`/`lookup`, recursive `resolve()`, and string helpers).
- **Cross-file reasoning:** **Policy DSL & grouping** (`unique`, `require`/`forbid matching`, positional `within`
  with `parent.*`, `before`, `after`, `same line as`, `adjacent to`, `unless`, and `group ... by (...)`) and
  **Service deps & layers** (`derive`, `join`, `left join`, multi-hop chaining, top-level `for each`, `transitive`,
  and `max depth`).

Loading an example asks before replacing edited work.

Use the **+** beside **Rule definitions** (or the **+** in the editor tabs) to add another `.rspot` file. New files
receive a small source template and an explicit `import` in `rules.rspot`. The fixed `rules.rspot` file is the entry
point; additional definition files have their own editable buffers and tabs. Nested relative imports, shared
dependencies, cross-definition joins, and imported inline tests run through the WASM engine. Errors in imported
files open the correct definition and select its original byte span.

**Import .rspot files…** selects multiple existing rule files at once (up to 16 MiB total, strict UTF-8, rejecting
duplicate filenames in the batch). If you include `rules.rspot`, it replaces only the entry text (preserving existing
additional definitions unless a path collides) and its explicit import statements determine the active suite.
Otherwise the new files are imported from the existing entry automatically. Conflicting paths leave the workspace
unchanged. Use ZIP import to retain nested directory paths, since the ordinary file picker supplies filenames without
their parent directories.

Choose **Multi-file rule suite** for a working example with separate rules and tests. The entry file is retained
when other definitions are deleted. Import paths are explicit: after renaming or deleting an imported file, update
its import statements to match; unresolved imports produce located diagnostics.

The playground opens in a light workspace inspired by the references in `assets/`. Use the theme button for a
dark appearance. The explorer separates rule definitions from input files; the editor and results appear side by
side. Source tabs and the **Target** selector switch between input files, while **rules.rspot** returns to the
rule definition. Both editor buffers stay mounted when switching between rules and the active input.

**Auto-run** refreshes the active view after 350 ms without edits. Turn it off to run manually.
**Ctrl / Cmd + Enter** runs the active view; **Tab / Shift + Tab** indents or outdents code, and **Escape** leaves
the editor. Monospaced text prefers **Liga Comic Mono** when installed, falling back to system monospace fonts.
Editor lines are 18 pixels high at every viewport size; syntax colour, line numbers, cursor positions, and
scrolling remain synchronized. The textarea is the sole scroll source; its paint layer and gutter follow the
same offsets, and bottom padding keeps the final line clear of the horizontal scrollbar. Drag the divider
between editor and results to resize the workspace, or focus it and use the arrow keys (5% step), **Home** (25%), or
**End** (75%). Expand results with its top-right control to inspect larger reports. The explorer supports collapsible
folders, and the toolbar supports renaming and deleting input files and additional `.rspot` definitions (**Rename**
and **Delete** are hidden and disabled on `rules.rspot`).

The overview shows execution time for the last operation, workspace findings, inline tests passed, and tokens for
the target file. Counts are calculated from engine responses. Changing the workspace clears obsolete counters;
background requests discard outdated results. Tokens, parse matches, facts, and inline tests are prepared on
startup, so their counts appear without opening the tabs. Switching to a prepared view reuses its response and
recorded execution time; editing the workspace or selecting another target invalidates the affected results
(changing **Target** refreshes overview/file views even when Auto-run is disabled). The run button label matches the
active view (**Run analysis**, **Tokenize file**, **Parse file**, **Extract facts**, or **Run tests**) and
explicitly reruns the active operation. Click a counter to open its corresponding view.
With Auto-run enabled, edits refresh findings across the entire workspace as well as tokens, parse matches,
facts, and tests, whichever tab is visible. With Auto-run disabled, clicking the run button refreshes the invalidated
views together. An `!` badge indicates an engine error for that view (note: existing top overview counters are not
cleared when a refresh returns an error); open the view to see its current error details.
The five result badges reserve space for three centered digits, keeping their width stable from 0 through 999;
larger counts expand instead of being clipped.

The five views answer different debugging questions:

| View | Scope | Shows |
| --- | --- | --- |
| Findings | Every source file | Severity, rule ID, location, source preview, and why text. |
| Tokens | Active file | Recognized tokens, lowered token definitions, unknown text, and byte spans. |
| Parse tree | Active file | Matched pattern rules, captures, token steps, and explicit skips. |
| Facts | Active file | Selectable record cards and a typed field and metadata inspector. |
| Tests | Rule definition | Single-file and multi-file inline tests with pass/fail details. |

Click a finding, token span, capture, or inspector location to select its exact text in the editor. Navigation
opens the appropriate file tab and converts UTF-8 byte spans to textarea offsets, including Unicode. Use the text
filter in any visual view and severity filtering in Findings. **Copy current JSON results** copies the complete
engine response, independent of display filters.

Parse tree and Facts offer **Visual** and **JSON** modes. The parse tree branches into named captures and the
actual matched token sequence, including explicit skips. Fact connectors indicate membership in a source plan;
they do not assert relationships between records. Select a fact card to inspect all typed fields, computed values,
and implicit metadata. The quick guide in the header explains the workflow and shortcuts.

**Export ZIP** saves `rspot-workspace.zip` with `rules.rspot`, additional definitions at their relative import paths,
and source files beneath `files/`. **Import** replaces the workspace only after the archive validates. Existing
single-definition ZIPs remain compatible. You can edit these files with ordinary archive tools and import them again.
The `files/` directory is reserved for source inputs, so additional definitions must use other paths.
Stored and deflated UTF-8 ZIP entries work; ZIP64, encryption, and split archives are unsupported. Workspaces
are limited to 99 additional definition or source files (directory entries also count toward the 100-entry limit) and
16 MiB including archive overhead; imports also limit expanded data to 16 MiB.
Deflated imports require a browser with `DecompressionStream("deflate-raw")` support. Exported ZIPs use stored
entries and do not require decompression support.

Work stays in memory; export before closing or reloading. Presets and virtual definition imports work without
host filesystem access. Analysis runs in a local Web Worker so the editors remain responsive.
Results from outdated requests are ignored.
If workers are unavailable, the engine falls back to execution on the UI thread.

Run the API and bundled event-flow tests from `app/` after building:

```sh
node playground/tests/workspace.mjs
node playground/tests/editor.mjs
node playground/tests/editor-controller.mjs
node playground/tests/overview.mjs
node playground/tests/ui.mjs
```

The workspace suite uses the compiled engine to verify operation selection and ZIP round trips, including a standard
deflated ZIP fixture and cross-file joins. The UI suite runs the generated bundle with its real embedded engine
and a minimal DOM adapter, without network APIs, exercising editors, views, errors, and import/export. The editor
suite verifies syntax segments, Unicode offsets, and the executable examples.
The overview suite checks prepared responses, request reuse, independent failures, and stale-result invalidation.
The editor controller suite checks scrolling offsets, scrollbar clipping, and final-line preservation.

For actual browser checks, install Playwright separately as test tooling and run:

```sh
node playground/tests/browser.mjs /path/to/playwright/index.mjs
```

This opens the file URL in Chromium with network access disabled and checks workers, all views, source navigation,
filters, editing, keyboard controls, file tabs and renaming, visual inspection, themes, ZIP downloads, and layouts. Set
`RSPOT_SCREENSHOTS=/tmp/rspot-previews` to capture screenshots at 390, 768, 1280, and 1440 pixels. Playwright and
Chromium are only needed for these optional browser tests; they are not included in the shipped playground.
