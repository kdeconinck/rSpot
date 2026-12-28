# Offline browser playground

Build from `app/` with Rust (the `wasm32-unknown-unknown` target) and Python 3:

```sh
cargo build -p rspot-wasm --target wasm32-unknown-unknown --release
python3 playground/build.py
```

Open `playground/dist/index.html` directly in a modern browser. No HTTP server, package installation, network,
or backend is needed. The generated `dist/` folder can also be hosted on any static host or copied to another
computer. The build embeds WASM in a classic script so `file://` works without fetching assets or loading modules.
Pass a different WASM path to `build.py` if using a custom Cargo target directory.

Edit `rules.rspot`, add source files with relative paths, and press **Run**. Switch between **Diagnostics** (all
files), **Tokens**, **Parse Tree**, **Facts** (the active file), and **Tests** (inline single-file and multi-file
tests). Parse trees expose captures, token steps, and skipped spans. Facts expose typed fields and metadata.
Edits clear stale results; selecting a view runs it. Definition and evaluation errors retain byte spans.

**Export ZIP** saves `rules.rspot` plus source files beneath `files/`. **Import ZIP** replaces the workspace only
after the archive validates. You can edit these files with ordinary archive tools and import them again.
Stored and deflated UTF-8 ZIP entries work; ZIP64, encryption, and split archives are unsupported. Workspaces
are limited to 99 source files and 16 MiB including archive overhead; imports also limit expanded data to 16 MiB.
Deflated imports require a browser with `DecompressionStream("deflate-raw")` support. Exported ZIPs use stored
entries and do not require decompression support.

Work stays in memory; export before closing or reloading. Rule definitions must be self-contained (presets work;
filesystem imports must be combined first). Operations run synchronously, so large inputs can briefly block the UI.

Run the API and bundled event-flow tests from `app/` after building:

```sh
node playground/tests/workspace.mjs
node playground/tests/ui.mjs
```

The first suite uses the compiled engine to verify operation selection and ZIP round trips, including a standard
deflated ZIP fixture and cross-file joins. The second runs the generated bundle with its real embedded engine
and a minimal DOM adapter, without network APIs, exercising editors, views, errors, and import/export. These
checks do not replace a visual layout check in a browser.
