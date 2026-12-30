# Compose rule suites

Keep one entry file for callers while splitting independent policies and tests into focused modules.

## Create an entry point

```text
policies/
├── rules.rspot
├── config/
│   └── settings.rspot
└── code/
    └── conventions.rspot
```

In `rules.rspot`:

```rspot
import "config/settings.rspot"
import "code/conventions.rspot"
```

An optional semicolon may follow an import. A file can contain only imports, only `define` helpers, only `files`
declarations, or combine them with local source blocks, joins, and tests. Import paths resolve relative to the file
containing the import.

```sh
rspot test policies/rules.rspot
rspot analyze policies/rules.rspot repository
```

Source globs resolve relative to `repository` here. They are independent of where the imported definition lives.

## Understand loading and names

Dependencies load depth-first in import order before local declarations. Each canonical file loads once, including
shared dependencies. Cycles and missing files are errors. Source names must be unique across the full suite.
Top-level `define` expressions, `files` declarations, shared `pattern` declarations, and joins compile after all
files are loaded, so they work in any order across imports. Tests from all reachable definitions run together.

Keep custom `token` declarations inside their owning source. Reusable `pattern` declarations can live either inside
their owning source or at the top level to share across imported files. Imports compose definitions; they do not
create language namespaces for source names.

## Debug an imported definition

Syntax and lowering errors retain the originating definition file and local span. A missing import points to the
importing definition's string location. In the playground, clicking the error opens the corresponding rule file.

Changing an imported file invalidates the CLI analysis cache for the suite. Unreferenced files do not participate
just because they happen to be next to the entry point.

## Compose virtual browser files

The [playground](playground-guide.md) has a fixed `rules.rspot` entry. Add more definitions with the **+** control; it
creates an explicit import in the entry. When manually renaming a definition, update references to that filename.
ZIP export preserves the relative rule paths.

The [WebAssembly API](browser-api.md) accepts an explicit `{ entry, files }` project. Imports resolve only against
those supplied virtual files. Absolute paths, workspace escapes, cycles, and excessive import depth are rejected.
No host files or network imports are loaded by the engine.
