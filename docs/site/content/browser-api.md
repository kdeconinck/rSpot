# WebAssembly API

`rspot-wasm` runs the core engine entirely in memory. It depends only on `rspot-core`, uses no host imports,
and needs no backend service, JavaScript package installation, or binding generator. The
[playground](playground-guide.md) provides editable rules and files, all operation views (including **Plan**,
workspace **Facts**, and suppressed findings), and ZIP import/export. Its build bundles WASM so it also opens directly
from disk without a server.

## Download the browser engine

The documentation build includes the [JavaScript wrapper](downloads/browser.mjs) and
[compiled WebAssembly module](downloads/rspot_wasm.wasm). Serve both from your static application to use the example
below. For a `file://` application, use the playground's embedding approach instead of `fetch`.

## Build and verify

From `app/`:

```sh
rustup target add wasm32-unknown-unknown
cargo build -p rspot-wasm --target wasm32-unknown-unknown --release
cargo test -p rspot-wasm
node crates/rspot-wasm/tests/browser.mjs
node crates/rspot-wasm/tests/project-browser.mjs
```

The Node tests instantiate the actual compiled module through the same wrapper used in browsers. To use a
different Cargo target directory, pass the `.wasm` path as the first argument.

Copy `target/wasm32-unknown-unknown/release/rspot_wasm.wasm` and
`crates/rspot-wasm/browser.mjs` into your static application's assets. Load the wrapper from a JavaScript module:

```js
import { createEngine } from "./browser.mjs";

const response = await fetch("./rspot_wasm.wasm");
if (!response.ok) throw new Error(`Cannot load engine: ${response.status}`);
const engine = await createEngine(await response.arrayBuffer());
const definition = `source txt from "**/*.txt" {
  warn NO_TODO forbid "TODO" message "Remove TODO."
}`;
const file = { path: "notes.txt", text: "TODO" };

console.log(engine.analyze(definition, [file]));
console.log(engine.tokenize(definition, file));
```

The module can also be instantiated from a precompiled `WebAssembly.Module`. Each instance owns its request
and response buffers. Calls are synchronous and compile the definition afresh; use a Web Worker for larger inputs.

## API

Every method returns `{ ok: true, result: ... }` or `{ ok: false, errors: [...] }`. Findings of any severity and
failed inline test expectations are successful operation results. Syntax, lowering, and evaluation failures return
the error envelope. Invalid JavaScript argument types throw `TypeError`; encoded requests larger than `0xffffffff`
bytes throw `RangeError`.

| Method | Result |
| --- | --- |
| `tokenize(definition, file)` | Array of `{ source, data: { tokens, unknown, ignored, definitions } }`. |
| `parse(definition, file)` | Array of `{ source, data: { stream, matches, factMatches } }`. |
| `inspect(definition, file)` | Array of `{ source, data: facts }` (local computed fields only). |
| `inspectAll(definition, files)` | `{ facts, unique, groups, joins }` across the full workspace. |
| `plan(def)` | `{ imports, defines, fileSets, expansions, sources, crossPlan, uniqueRules, joins, groups, ... }`. |
| `test(definition)` | Array of `{ name, passed, failure }` for single-file and multi-file inline tests. |
| `analyze(definition, files)` | Diagnostic array sorted by path, byte offset, and rule ID. |
| `suppressed(definition, files)` | Array of `{ diagnostic, directiveLine, reason }` for `spot:ignore` hits. |

Inside those payloads: `tokens` items are `{ id, span, text }`, `unknown` items are spans, `ignored` items are
`{ kind, span, text }` (`comment`, `string`, or `interpolation`), and `definitions` items are `{ id, pattern }`.
`matches` items are `{ ruleId, severity, span, outerSpan, reportCapture, wherePassed, isInner, captures, steps }`,
`factMatches` items are `{ factName, span, outerSpan, isInner, captures, steps }` (where `captures` maps names to
spans and `steps` items are `{ kind: "token", id, span }` or `{ kind: "skip", tokenCount, span }`).
`facts` items are `{ name, path, dir, fileName, ext, line, span, fields }`. `inspectAll` evaluates cross-fact
computed fields and `derive`/`transitive` rules before returning `{ source, data }` fact groups plus `unique`,
`groups`, and `joins` traces. `plan` returns load-ordered `imports`, validated `defines`, `fileSets`, and call
`expansions`, lowered `sources` (with optional `fileSet` name alongside resolved `includes`/`excludes`), topologically
ordered
`crossPlan` steps (with `on`, `maxDepth`, `reason`, and `dependencies`), and cross-file rule metadata.

Files are `{ path, text }` objects with UTF-8 text and paths relative to a virtual workspace. Backslash path
separators normalize to `/`; duplicate normalized paths are rejected. Source globs and exclusions select files for
all operations. Debug operations require exactly one file, report every matching source block, and return a
`request` error if no source block matches. Analyze includes cross-file uniqueness, cross-source joins, `derive`,
deferred cross-fact computed/fact rules, `group`, and top-level `for each` query rules after per-file evaluation
(and passes all of them to multi-file tests). No files are read, written, cached, or fetched.

Each operation accepts either a self-contained definition string or a virtual project:

```js
const project = {
  entry: "rules.rspot",
  files: [
    { path: "rules.rspot", text: 'import "checks/todo.rspot"' },
    { path: "checks/todo.rspot", text: `source txt from "**/*.txt" {
      warn NO_TODO forbid "TODO" message "Remove TODO."
    }` },
  ],
};
console.log(engine.analyze(project, [{ path: "notes.txt", text: "TODO" }]));
```

Projects resolve imports relative to their containing definitions. Dependencies load depth-first in import order,
once per canonical virtual path; only files reachable from the entry participate. Joins, `derive`, cross-fact plans,
`group`, and top-level `for each` rules compile after all sources, and inline tests from imported files run
together. Missing files, cycles, syntax errors, and lowering failures retain the original definition path and local
byte span. Paths use normalized slashes and `.` / `..` segments; empty paths, paths containing `:` or control
characters, absolute paths, and escapes outside the virtual workspace are rejected. Import depth is limited to 128
files. No imports are fetched or loaded from the host filesystem. Legacy string requests still reject imports.

Spans contain zero-based UTF-8 byte offsets with exclusive ends. Diagnostic positions are one-based lines and
Unicode character columns. Severities are `error`, `warn`, and `info`. Diagnostics include rule ID, file path,
span, start/end positions (all `null` for unlocated `require any` findings), interpolated message, nullable
`why`, and nullable `fix` (`{ span, replacement }`). `plan` rule entries on `forbid` rules include nullable `fix`
display text. Parse matches retain captures and token/skip
steps. Facts retain typed fields and file metadata. Token definitions include IDs and Rust debug labels for their
lowered patterns; treat these labels as display text rather than a stable machine-readable grammar.

Errors include `kind` (`request`, `definition`, or `evaluation`), `message`, and nullable `span`. Evaluation errors
also include `path` and `subject`. Project definition errors include their originating `path`; spans refer to that
file's supplied text. Legacy string definition errors retain their existing schema without a path.

## Rust Library API

`rspot-wasm` also builds as an `rlib` exporting `DefinitionProject<'a>`, `execute`, and `execute_project` for
direct in-memory use from Rust without going through the WebAssembly frame ABI.

## Raw ABI

The wrapper encodes a request as consecutive little-endian `u32` byte lengths followed by UTF-8 bytes:
operation, definition, then zero or more path/text pairs. Call `rspot_input(length)`, fill the returned memory range,
then call `rspot_run()`. Its return value is the response pointer; `rspot_output_len()` gives the byte length.
Decode that range as UTF-8 JSON. Truncated frames, invalid UTF-8, and missing or unpaired fields return request errors.

Project requests use `project/<count>/<operation>` as their operation field and the entry path as the second field.
The first `<count>` path/text pairs are definition files; remaining pairs are target inputs. Invalid or out-of-range
definition counts return request errors. The frame encoding and memory ownership are unchanged.

The input pointer expires on the next `rspot_input` or `rspot_run`; the output pointer expires on the next
`rspot_run`. Reacquire memory views after calls because the module can grow memory. Buffers belong to the instance
and must not be freed by the host. Dropping the instance releases its memory.

## Embed with a responsive interface

Engine calls are synchronous and compile the definition for each request. Place them in a local Web Worker for
larger inputs, associate requests with IDs, and discard results from obsolete input revisions. The playground does
this already. Keep virtual file paths stable to preserve source selection and error navigation.

An `ok: true` response from `test` can still contain failing expectations. An `ok: true` response from `analyze` can
still contain error-severity findings. Your integration must inspect those returned models to decide its own
success state; the envelope tells you whether the operation executed successfully.
