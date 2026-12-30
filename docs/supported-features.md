# What's Supported (Reference)

This page is a complete, honest reference for what **rSpot** supports today, how every piece behaves, and what is
not implemented yet. Every example below works with the current CLI.

## CLI Commands

| Command | Usage | Exit code |
| --- | --- | --- |
| `analyze` | `rspot analyze [options] <def> <dir>` | `1` if any `error` finding or load/eval failure, else `0` |
| `test` | `rspot test [-n\|--no-color] <def>` | `1` if any inline test fails or load failure, else `0` |
| `plan` | `rspot plan [-v\|--verbose] [-n\|--no-color] <def>` | `1` on load/compile failure, else `0` |
| `tokenize` | `rspot tokenize [--show-ignored] [-n\|--no-color] <def> <file>` | `1` on load/read failure, else `0` |
| `parse` | `rspot parse [-n\|--no-color] <def> <file>` | `1` on load/read/eval failure, else `0` |
| `inspect` | `rspot inspect [--fact <name>] [-n\|--no-color] <def> <file\|dir>` | `1` on error, else `0` |

Color output is enabled automatically when stdout is a terminal, disabled when piped or when `NO_COLOR` is set to a
non-empty value, and always disabled with `-n` / `--no-color`.

`analyze` supports `--format text|json|sarif|html|github`, `-g`/`--group-by file|diagnostic`, `--show-snippets`,
`--show-suppressed`, `--select`, `--ignore`, `--severity`, `--baseline`, `--write-baseline`, `--fix`, and `--no-cache`.
`--fix` applies declared `forbid` rule fixes per file in a bounded loop (10 passes) with cycle rollback, respecting
filters, inline suppressions, and baselines; it cannot be combined with `--write-baseline`. Without `--fix`, JSON
emits `fix` objects, SARIF emits `fixes`, and the HTML dashboard shows a read-only `fix available` pill next to the
rule ID (omitted whenever `--fix` is used).
`--show-snippets` adds source lines, caret underlines, and rule explanations to text findings, and embeds matched text
and nearby context in SARIF and HTML reports. JSON, SARIF, HTML, and GitHub emit reports without the terminal banner
or color. The HTML dashboard supports local SARIF import, duplicate merging, filters, and saving the combined file.
See the [CLI reference](site/content/cli.md) and [dashboard guide](site/content/ci.md#explore-an-html-dashboard).

## Composing Suites (`import`)

```rspot
import "rules/config.rspot"
import "rules/application.rspot";
```

- Imports are top-level declarations; paths are relative to the file declaring the import, with optional `;`.
- Files can contain just imports or mix imports with local sources, joins, and tests.
- Dependencies load depth-first in import order before local declarations. Each canonical file loads once, so
  repeated imports and shared dependencies do not duplicate rules or tests. Cycles are errors.
- Source names must be unique across the complete suite; joins resolve after every source has been loaded.
- Imported single-file and multi-file tests run with `rspot test`; every CLI command supports composed suites.
- Source globs remain relative to the analyzed directory, independent of the definition file's directory.
- Missing imports and cycles point to the import string. Syntax and lowering errors point to their original file.
- Changing any imported file invalidates cached analysis results.

## Named Expressions (`define`)

```rspot
define component_name(text) = text.lower().replace(".", "_")

source Code from "**/*.cs" {
  fact Component per file {
    component = component_name(file.dir.last("/"))
  }
}
```

- Top-level declaration with zero or more parameters and one expression body.
- Bodies may only use parameters, literals, operators, string helper methods, and other definitions (not fact fields,
  captures, `format`, cross-fact queries, or scoped pattern operators).
- Callable in computed fields, `where`, and `unless` (not in templates yet).
- Expanded before evaluation; `rspot plan` displays each definition and what every call expands to.
- Works across `import` in any order; `define`-only files are allowed.
- `define` and definition names remain usable as capture, field, and fact names.
- Compile-time errors with exact positions cover duplicate names, built-in function collisions (`count`, `sum`,
  `lookup`, `format`, `resolve`, `item`, `item_count`, `has_comment`), reserved expression names (`exists`, `all`,
  `any`, `none`, `in`, `not`, `true`, `false`) as definition or parameter names, duplicate parameters, unknown names
  in bodies, unknown definitions, wrong argument counts, and direct/indirect recursion. Errors caused by arguments
  point to the argument itself.

## File Selection (`source`, `from`, `excluding`, `files`)

A `.rspot` file can contain one or more `source` blocks. Each `source` scans matching files in a single pass:

```rspot
files ProductionCode = "**/*.cs" excluding "**/*Tests/**", "**/*.Tests.*/**", "**/obj/**", "**/bin/**"

source Code from ProductionCode {
  // rules, tokens, patterns, facts, ignores...
}

source Api from ProductionCode excluding "**/Generated/**" {
  // inherits ProductionCode exclusions and adds "**/Generated/**"
}
```

- Top-level `files` declarations use the same comma-separated include and `excluding` glob lists as `source`.
- A `source` uses either one named file set or literal globs; its own `excluding` list is appended to the set's.
- File sets expand before file discovery, and `rspot plan` displays each file set plus the name and resolved globs
  on each referencing source.
- Works across `import` in any order; `files`-only files are allowed; `files` remains usable as a capture, field, and
  fact name.
- Compile-time errors report exact positions for duplicate file set names and unknown file set references.
- You can list multiple comma-separated globs in both `from` and `excluding`.
- Individual rules can also exclude files with `excluding "<glob>"` placed **after** `forbid` (or `unique` /
  `for each`).
- Supported glob syntax (paths normalized to `/`):
  - `**` — matches zero or more directories
  - `*` — matches any characters within one path segment
  - `?` — matches any single character
- Symlinked files and directories are skipped during directory walks.

## Skipping Comments & Strings (`ignore`)

Inside a `source` block:

```rspot
ignore comments "//", "#", "/*".."*/"
ignore strings "\"", "@\"".."\"" except "$\"".."{"
```

- Single-string markers (`"//"`, `"#"`) skip until the end of the line (or end of file).
- Paired markers (`"/*".."*/"`) skip until the closing marker (or end of file).
- String escaping depends on the delimiter: paired delimiters (e.g. `@"`..`"`) use doubled closing quotes (`""`) only,
  single delimiters other than backticks use backslash escapes (`\"`) only, and backtick strings (`` ` ``) have no
  escape handling.
- `except "<prefix>".."<open>"` pauses skipping inside interpolated expressions (such as C# `$"...{expr}"` or
  JavaScript `` `...${expr}` ``) so code inside the holes is still analyzed. Interpolation strings always use
  backslash escaping (even for verbatim interpolated prefixes like `$@"`).
- When a pattern in the same `source` uses the built-in `str` token, plain `"..."` strings are still emitted as
  `str` tokens instead of being skipped — so rules can capture string values while comments and verbatim strings
  remain skipped.

## Tokens & Patterns

Inside a `source` block, you can mix inline literals with built-in classes, custom tokens, and reusable patterns.

### Inline Literals & Word Boundaries

- Exact text in double quotes: `"TODO"`, `"console"`, `"."`, `"=="`.
- Longest match always wins (`"=="` beats `"="`).
- Alphanumeric literals obey word boundaries automatically (`"if"` never matches inside `iff`).

### Built-In Token Classes

| Token | Matches |
| --- | --- |
| `ident` | Identifiers (letters, digits, `_`) |
| `int` | Integer literals |
| `str` | Quoted string literals |
| `doc_comment` | Whole comment matching an exception declared in `ignore comments ... except ...` |
| `newline` | Line break |
| `parens` | Balanced `(...)` group (ignoring comments/strings inside) |
| `braces` | Balanced `{...}` group (ignoring comments/strings inside) |
| `brackets` | Balanced `[...]` group (ignoring comments/strings inside) |

### Custom `token` Declarations

```rspot
token hex = '0' 'x' ('0'..'9' | 'a'..'f' | 'A'..'F')+
token line_text = (~'\n')*
```

Supports single characters (`'a'`), character ranges (`'a'..'z'`), negation (`~'\n'`), alternation (`|`),
parenthesized grouping, and quantifiers (`?`, `*`, `+`).

### Pattern Combinators & Captures

| Feature | Example | Notes |
| --- | --- | --- |
| Sequence | `"console" "." "log"` | Matches tokens in order, ignoring whitespace between them |
| Alternation | `"MapGet" \| "MapPost"` | Matches the first succeeding branch |
| Grouping | `("A" \| "B")` | Groups items for alternation or quantifiers |
| Optional | `str?` | Zero or one |
| Zero or more | `("." ident parens)*` | Repeats with backtracking |
| One or more | `ident+` | One or more repetitions |
| Flat skip | `"(" ... ")"` | Skips tokens flatly up to the next anchor (not balanced) |
| Lookahead | `[not] followed by "if"` | Zero-width forward check; no tokens consumed, no captures inside |
| Lookbehind | `[not] preceded by "unsafe"` | Zero-width backward check; no tokens consumed, no captures inside |
| Named capture | `name:ident`, `args:parens` | Captures span for `where`, `message`, `why`, or `fact` |
| Reusable pattern | `pattern verb = "GET" \| "POST"` | Source-local, or top level across `import`s; cycle-safe |

If a named capture appears in only *some* branches of an alternation (`(a:ident | "none")`), rSpot reports a
compile-time error so messages and conditions can never read an unbound variable.

## Rules & Severities

Every rule begins with a severity level:

- `error` — causes `rspot analyze` to exit with code `1`
- `warn` — reported, exits `0` (unless an error also occurs)
- `info` — informational finding, exits `0`

Supported rule forms:

### 1. `forbid` (pattern match inside one file)

```rspot
warn NO_CONSOLE_LOG
  forbid "console" "." "log" "(" ... ")"
  excluding "**/tests/**"
  message "Remove console.log call."
  why "Use the structured logger instead."
```

Supports an optional nested `match` on a trailing balanced delimiter, keeping the diagnostic span on the inner
match:

```rspot
info SUPPRESS_EMPTY_REASON
  forbid "SuppressMessage" parens match ("Justification" "=" reason:str)
  where reason.unquote().trim() == ""
  message "SuppressMessage has an empty justification ({reason})."
```

Use `report <capture>` (after `where` / `excluding`, before `message`) to point the diagnostic at one capture
instead of the whole match. Tokens before or after it still have to match but are not underlined; this acts as a
lookbehind / lookahead for reporting:

```rspot
warn NO_GET
  forbid "app" "." verb:ident
  where verb == "Get"
  report verb
  message "Use MapGet instead of '{verb}'."
```

`report` must name a capture bound on every match and cannot be combined with a nested `match`. `report` is a
reserved word inside patterns. `forbid` rules cannot reference `file.*`, `line`, `end_line`, or `span` in `where`
or templates.

`forbid` rules also accept an optional single-edit `fix` clause after `message` (and optional `why`), before optional
`tags`: `fix "<template>"`, `fix <capture> with "<template>"`, `fix before [<capture>] "<template>"`,
`fix after [<capture>] "<template>"`, or `fix delete [<capture>]`. All declared fixes are treated as safe, templates
stay strictly literal (decoding `\n`, `\r`, `\t`, `\\`, `\"` and supporting `"""..."""`; use `.indent(prefix)`,
`line_indent(capture)`, and `next_indent(capture[, "fallback"])` to match existing indentation), and `rspot plan`
prints each lowered `fix:` clause. Inline tests can assert fixed output and convergence with
`expect RULE at <line> fix """..."""`.

### 2. `fact` & `for each` (structured extraction + rules)

```rspot
fact Route match verb:ident path:str chain:("." ident "(" str ")")* {
  has_tag = chain contains ".WithTags("
}

warn ROUTE_MISSING_TAG
  for each r in Route
  where !r.has_tag
  message "Route '{r.verb} {r.path.unquote()}' in '{r.file.name}' is missing '.WithTags(...)'."
```

Every extracted fact automatically carries these implicit metadata fields:

| Field | Meaning |
| --- | --- |
| `file.path` | File path relative to the analyzed folder (normalized with `/`) |
| `file.dir` | Directory containing the file |
| `file.name` | File name including extension |
| `file.ext` | File extension without the leading dot |
| `line` | 1-based line number where the fact starts |
| `end_line` | 1-based inclusive line number where the fact ends (see availability note below) |
| `start` | 0-based byte offset where the fact starts (integer) |
| `end` | 0-based exclusive byte offset where the fact ends (integer) |
| `span` | Byte range (`start..end`) as text (`<`/`<=`/`>`/`>=` rejected; use `start`/`end`) |

Implicit metadata availability varies by context: top-level `join`, `group`, `derive`, top-level `for each`, and
deferred cross-fact computed fields expose all 9 fields. `unique` rules do not expose `end_line`, source-scoped
`for each` rules expose `end_line` only when their `where` filter uses cross-fact expressions, and local computed
fields only expose `file.path`, `file.dir`, `file.name`, and `file.ext`.

Computed fields can read `file.path`, `file.dir`, `file.name`, and `file.ext`, for example to derive a join key:

```rspot
fact Settings match "settings" braces {
  project = file.dir.first("/workspaces")
}
```

Computed fields on `fact` and `derive` rules (and `where` clauses on `derive` and top-level `for each` rules) can
also query other facts across files and sources using existing join relations (`matching ... on (...)`, `within`,
`before`, `after`, `same line as`, `adjacent to`):

```rspot
fact Route match verb:ident path:ident handler:ident {
  has_doc = exists matching Docs.Doc on (verb, path)
  doc_count = count(matching Docs.Doc on (verb, path))
  service = lookup(matching Handlers.Handler on (handler == name), service).lower()
}
```

- `exists <relation> Source.Fact [on (...)]` returns `true` when at least one other fact matches.
- `count(<relation> Source.Fact [on (...)])` returns the number of matching facts as an integer.
- `sum(<relation> Source.Fact [on (...)], <field>)` returns the checked integer total of `<field>` across matching
  facts (`0` when none match; non-integer values and overflow fail loudly). Excludes self when both sides refer to
  the same `Source.Fact`, like `count`. `sum` remains usable as a capture name when not followed by `(`.
- `lookup(<relation> Source.Fact [on (...)], <field>)` returns `<field>` from the first matching fact (innermost
  for `within`, nearest following for `before`, nearest preceding for `after`, and sorted by `file.path` then
  `span.start` otherwise). Unmatched lookups return `0` for `line`/`end_line`/`start`/`end` and `""` for other fields
  (including booleans).
- `resolve(text, matching Source.Fact on (key), value[, open, close])` recursively expands delimiter-wrapped holes
  in `text` by matching each trimmed hole name against `key` on `Source.Fact` and substituting `value`.
  - Default delimiters are `"{"` and `"}"`; optional `open` and `close` string literals must be non-empty.
  - Outside a hole, doubled delimiters (`{{`, `}}`, or doubled custom delimiters) emit one literal delimiter
    without re-scanning; inside a hole, scanning stops at the first `close`, so `{{{id}}}` expands to `{<value>}`.
  - Empty and unmatched holes stay verbatim (preserving route parameters such as `{resourceType}`).
  - Duplicate keys pick the first fact ordered by `file.path`, then `span.start`, excluding self when targeting
    the same `Source.Fact`.
  - Detects cycles at runtime, caps recursion depth at `16`, and allows repeated or diamond references.
  - `key` must be a single dotted field name on `Source.Fact`; `resolve` cannot be used in `forbid`, `unique`,
    `unless`, or `group` rules.
- `matching ... on (...)` accepts shorthand `key` or `left_key == right_key` pairs, including dotted names.
- When both sides refer to the same `Source.Fact`, a fact never matches itself.
- Cross-fact computed fields are evaluated after extraction in topological order alongside `derive` rules; cycles,
  unknown target facts, unknown join keys, and unknown lookup fields fail at compile time.
- Cross-fact computed fields cannot use scoped pattern operators (`contains`, `count(target, pattern)`, `all`/`any`/
  `none`, `item`, `item_count`). Single-file `rspot inspect` evaluates local computed fields only.

A `fact` can also end with a nested `match` on its last balanced group. One fact is extracted per inner match, with
the outer and inner captures as fields:

```rspot
fact Override match "\"feature_flags\"" ":" braces match (key:str ":")
```

Use `per file` instead of `match <pattern>` to emit exactly one fact for every matching file — including empty files
and files containing only ignored comments — anchored at line `1` with an empty span (`0..0`):

```rspot
source Readme from "**/README.md" {
  fact File per file {
    is_root = file.dir == ""
  }
}
```

`per file` facts carry all implicit metadata, support local and cross-fact computed fields, and work in
`require`/`forbid` joins, `derive`, `group`, `unique`, `for each`, and cross-fact expressions. `per` remains usable
as a fact or capture name.

### 3. `unique` (duplicate detection across files in a source)

```rspot
error DUPLICATE_RULE
  unique Rule by (file.dir, name)
  message "Duplicate rule '{name}' in package '{file.dir}'."
```

Keys can be captured fields, computed fields, or dotted metadata fields like `file.dir`. `message` and `why` templates
on `unique` rules can only reference fields listed in `by (...)`.

### 4. Top-level Joins (`require` / `forbid matching`)

Placed **outside** `source` blocks so they run after all referenced sources finish parsing:

```rspot
warn MISSING_DEV_SETTINGS
  require AppSettings.Settings matching DevAppSettings.DevSettings on (file.dir)
  message "Directory '{file.dir}' is missing 'appsettings.Development.json'."

warn UNUSED_IMPORT
  require Policy.Import matching Policy.Usage on (file.path, alias)
  message "Import alias '{alias}' in '{file.path}' is never used."

error ENV_VAR_NOT_READ
  require A.Variable matching B.Setting on (component, setting)
  message "'{component}' doesn't read '{name}'."
```

`require` flags any left-hand fact with no matching right-hand fact on the given key(s). `forbid matching` flags
any left-hand fact that *does* match a right-hand fact on the given key(s). In top-level `require`/`forbid ...
matching ... on (...)` rules, join keys must have the same field name on both sides (unlike `derive` and cross-fact
expressions, which accept `left_key == right_key`). `message` and `why` templates can reference implicit metadata and
every field of the left fact — not only the `on (...)` join keys. Unknown placeholders still fail at compile time at
their message or `why` literal location, and `parent.*` stays limited to `forbid ... within`.

Use a positional relation instead of `matching ... on (...)` to relate facts within the same file:

| Relation | Matches when (same `file.path`) |
| --- | --- |
| `within <Right>` | `right.span.start <= left.span.start && left.span.end <= right.span.end` |
| `before <Right>` | `left.span.end <= right.span.start` |
| `after <Right>` | `right.span.end <= left.span.start` |
| `same line as <Right>` | `left.line <= right.end_line && right.line <= left.end_line` |
| `adjacent to <Right>` | `left.end_line + 1 == right.line` or `right.end_line + 1 == left.line` |

```rspot
info SHARED_IN_ALLOW
  forbid Rego.SharedUse within Rego.AllowRule
  message "shared.{name} used inside '{parent.name}' (line {line})."
```

`forbid <Left> <rel> <Right>` flags left facts that satisfy the relation; `require <Left> <rel> <Right>` flags left
facts that satisfy it for none. Messages can use every field of the left fact. When both sides refer to the same
`Source.Fact`, a fact never matches itself. For `forbid ... within`, templates and `unless` conditions can also read
fields and metadata of the innermost enclosing right fact via `parent.<field>` (not available on `require ... within`,
where no container matched).

Add `unless` clauses before `message` to skip left facts. `unless <expr>` skips a left fact when the condition over
its fields (bare names, plus `file.*`, `line`, `end_line`, `span`, and `parent.*` for `forbid ... within`) holds;
`unless matching Source.Fact on (keys)` and any positional form (`unless within`, `unless before`, `unless after`,
`unless same line as`, `unless adjacent to`) skip it when a matching right fact exists. A left fact matching any
`unless` clause is skipped, for `require` and `forbid` alike:

```rspot
error UNDOCUMENTED
  require Api.Endpoint matching Docs.Doc on (verb, path)
  unless verb == "OPTIONS"
  unless matching Waivers.Waiver on (path)
  unless within Api.GeneratedBlock
  message "{verb} {path} is not documented."
```

### 5. Top-level Grouping & Counting (`group ... by (...)`)

Placed **outside** `source` blocks to aggregate facts across files and sources after fact extraction finishes:

```rspot
warn PACKAGE_NO_ALLOW
  group Policy.Package by (file.dir)
  where count(Policy.Allow) == 0
  message "Package '{file.dir}' has no allow rule."

warn TOO_MANY_ALLOWS
  group Policy.Allow by (file.dir)
  where count() > 2
  message "Directory '{file.dir}' has {count} allow rules."
```

- Facts are grouped by the composite `by (...)` key tuple; each violating group emits **one** diagnostic anchored on
  the group's first target fact (ordered by `file.path`, then `span.start`).
- `count()` returns the number of target facts in the group. `count(Source.Fact)` returns the number of facts from
  `Source.Fact` whose `by (...)` key fields match the group (returning `0` when none match).
- `sum(<field>)` returns the checked integer total of `<field>` across target facts in the group. Fields may be
  integers or strict integer capture strings; non-integer values and overflow fail with an evaluation error at the
  offending fact's location.
- Every `by (...)` key field must exist on both the target fact and every counted `Source.Fact`.
- `where` is required on `group` rules. `count(target, <pattern>)` and `contains` cannot be used inside `group`.
- `message` and `why` templates can use group key fields, representative fact metadata (`file.*`, `line`, `end_line`,
  `span`), `{count}` (when no key field is named `count`), `{count()}`, any `{count(Source.Fact)}`, and any
  `{sum(<field>)}` used in `where`.

### 6. Repository-level Presence (`require any`)

Placed **outside** `source` blocks to report once when a fact has zero instances across the repository:

```rspot
error MISSING_LICENSE
  require any License.File
  message "The repository has no LICENSE file."
  why "Every repository must declare a license."
  tags "compliance"
```

- Pairs naturally with `fact File per file` so even an empty file satisfies the check. Also accepts derived facts.
- Emits an unlocated repository-level finding: text and HTML group it under `Repository`, JSON uses `null` location
  fields, SARIF omits `locations`, and GitHub output omits `file`/`line`/`endLine`.
- `message` and `why` cannot reference fact fields; placeholders are rejected at compile time.
- Baselines, tags, `--select`, `--ignore`, and `--severity` all apply. Inline `spot:ignore` suppressions cannot
  apply because there is no source file or line.
- Inline tests assert it with `expect RULE` (without `at <line>`).

### 7. Derived Joins & Fact Chaining (`derive`, `left join`, top-level `for each`)

Placed **outside** `source` blocks to materialize new facts from inner (`join`) or left outer (`left join`) joins,
chain three or more facts together, and query any extracted or derived fact with top-level `for each`:

```rspot
derive Flow.RouteHandler from Routes.Route
  join Handlers.Handler as h on (handler == name) {
    service = h.service
  }

derive Flow.RouteService from Flow.RouteHandler
  left join Services.Service as s on (service == name)

error BAD_ROUTE_SERVICE
  for each r in Flow.RouteService
  where !r.s.matched || r.s.owner == "legacy"
  message "Route '{r.path}' targets '{r.service}'."
```

- `join` emits one derived fact for every matching `(left, right)` pair (supporting one-to-many and many-to-many
  joins). `left join` also keeps unmatched left facts.
- `on (...)` accepts shorthand `key` (same field on both sides) or `left_key == right_key` pairs, including dotted
  field names.
- `as <alias>` prefixes right-hand fields as `<alias>.<field>` (including `<alias>.file.*`, `<alias>.line`,
  `<alias>.end_line`, and `<alias>.span`) and sets `<alias>.matched` to `true` when matched or `false` on unmatched
  `left join` rows. If omitted, the alias defaults to `right`.
- On unmatched `left join` rows, missing right-hand `line`, `end_line`, `start`, and `end` default to `0` and other
  right-hand fields (including booleans) default to `""`. Alias `file` is rejected to avoid shadowing implicit
  `file.*` metadata.
- Left-hand fields and metadata (`file.*`, `line`, `end_line`, `span`) carry through unchanged, so diagnostics on
  derived facts point back to the originating left fact.
- Optional `where <expr>` filters emitted rows before optional `{ field = expr }` computed fields are evaluated.
  Derived facts cannot use pattern `contains`, pattern `count(target, pattern)`, or group `count()`.
- `derive` rules are sorted topologically before lowering and evaluation, so declaration order does not matter;
  cyclic dependencies, duplicate outputs, conflicts with source facts, and colliding aliases fail at compile time.
- Derived `Source.Fact` records can feed downstream `derive`, `require` / `forbid` joins, `unless`,
  `group ... by (...)`, and top-level `for each <var> in <Source>.<Fact>` rules.

Use `transitive` to compute cycle-safe reachability (1+ hops) over a fact set for cycle detection and indirect layer
violations:

```rspot
derive Dep.Cycles from Dep.Edge
  transitive on (to == from) as end
  max depth 8
  where from == end.to

error CIRCULAR_DEP
  for each r in Dep.Cycles
  message "Circular dependency involving '{r.from}' ({r.depth} hop(s))."
```

- `transitive` accepts either `transitive on (<keys>) [as <alias>]` or `transitive [as <alias>] on (<keys>)`
  (default alias: `right`).
- Optional `max depth <N>` (positive integer `>= 1`, placed before `where` / `{`) caps BFS traversal at `N` hops
  (`max depth 1` emits only direct edges).
- Left-hand fields and metadata (`file.*`, `line`, `end_line`, `span`) come from the starting edge; reached-edge
  fields and metadata are exposed as `<alias>.<field>`; `depth` records the shortest hop count (`1` for direct
  edges, `2+` for indirect paths).
- Runs cycle-safe BFS per starting edge, deduplicating reached target keys so cycles terminate cleanly and diamond
  graphs emit one shortest-depth path per `(start edge, reached target key)`.
- `where` filters emitted rows without stopping intermediate edge traversal. Existing `depth` fields on the source
  fact fail at compile time with a collision error.
- `transitive` chains cleanly after `join`/`left join` derives (for example, enriching edges with layer metadata
  before computing reachability).

Use `union` to combine facts with the same field names from multiple sources (or derived facts) into one set:

```rspot
derive All.Permission from CSharp.Permission
  union Rego.Permission
  union Terraform.Permission
```

- Emits one fact for every input fact without deduplication.
- Every input must expose the exact same non-metadata field names; missing or extra fields fail at compile time and
  name the offending input.
- Fields and implicit metadata (`file.*`, `line`, `end_line`, `span`) carry over from each originating input fact.
- Output order is deterministic by file path, then span.
- Optional `where <expr>` and `{ field = expr }` computed fields work just like other derives; `union` inputs may be
  derived facts, and topological ordering and cycle detection still apply.
- `union` stays usable as a capture or fact name when not following `derive ... from <Source>.<Fact>`.
- Declaring the same derived output twice remains a compile-time error.

## Expressions (`where`, Computed Fields, Templates)

### Operators

- Comparisons: `==`, `!=`, `<`, `<=`, `>`, `>=` (captures matched by an `int` token compare numerically with `<`,
  `<=`, `>`, `>=` and against integer literals, while preserving raw text such as `"007"` in messages, `==`/`!=`,
  `in`, join keys, `unique`, `group`, and string helpers; values exceeding `i64` fail with an evaluation error when
  used numerically)
- Addition, subtraction, and string concatenation: `a + b` adds two integers (including `int` captures, checked;
  overflow is an evaluation error) or joins strings (including `int` capture + string); `a - b` subtracts two
  integers (checked). Mixed `int`/`str` types fail on `-` and when adding a literal integer to a string. Both are
  left-associative, bind tighter than comparisons and looser than `!` and `.method(...)`. `*`, `/`, and `%` are not
  supported.
- Formatted templates: `format("{prefix}/{path}")` uses the same `{expr}`, chained string helpers, `{{`/`}}`
  escapes, and compile-time placeholder checks as `message` and `why`, failing loudly on unbound placeholders or
  invalid calls at runtime. Plain `"..."` strings remain literal so `{...}` segments (such as route parameters) are
  never altered.
- Booleans (with short-circuiting): `!`, `&&`, `||`
- Set membership: `value in ("a", "b")` and `value not in ("a", "b")` compare with `==` against each item; items
  may be strings, integers, captures, or helper calls, and the list needs at least one item
- Scoped pattern checks: `target contains <pattern>` and `target does not contain <pattern>`
  (`target` may be a capture or, in `for each` rules, a fact field such as `r.body`)
- Scoped pattern counting: `count(target, <pattern>)` counts non-overlapping matches of `<pattern>` inside a capture
  or fact field as an integer, stripping outer `()`/`{}`/`[]` and honoring `ignore comments` / `ignore strings`.
  Works in `forbid` and `for each` `where` clauses and computed `fact` fields. Named and recursive `pattern`
  declarations are supported via each sub-pattern's own local token and pattern tables; unknown captures fail at
  compile time.
- Balanced-group iteration & indexing (honoring nested `()`/`{}`/`[]`, `ignore comments`, `ignore strings`, and
  interpolations after stripping outer delimiters):
  - `all <var> in <target> by "<sep>" (<expr>)` — `true` when `<expr>` holds for every top-level item (vacuously
    `true` on empty groups).
  - `any <var> in <target> by "<sep>" (<expr>)` — `true` when `<expr>` holds for at least one top-level item.
  - `none <var> in <target> by "<sep>" (<expr>)` — `true` when `<expr>` holds for no top-level item.
  - `item(<target>, "<sep>", <index>)` — returns the 0-based top-level item (negative counts from the end; `""` if
    out of range).
  - `item_count(<target>, "<sep>")` — returns the number of non-empty top-level items as an integer.
- Pattern-match quantifiers (non-overlapping matches inside `<target>`, stripping outer delimiters):
  - `all|any|none <var> in <target> matching (<pattern>) (<expr>)` — binds `<var>` to each matched slice and any
    guaranteed named capture `<cap>` inside `<pattern>` to `<var>.<cap>`.
- Comment inspection: `has_comment(<target>)` — returns `true` when `<target>` contains a comment matching the
  source's `ignore comments` rules (while honoring `ignore strings` and interpolation holes), returning `false` when
  no `ignore comments` rules are declared. `has_comment` remains usable as a capture name when not followed by `(`.
- Cross-fact lookup & expansion: `exists`, `count(<relation> ...)`, `lookup(...)`, and bounded `resolve(...)`
  (see [`fact` & `for each`](#2-fact--for-each-structured-extraction--rules)). `format` and `resolve` remain valid
  capture names when not followed by `(`.
- Group counting (in `group` rule `where` clauses only): `count()` and `count(Source.Fact)`.

### String Helper Methods

| Method | Behavior |
| --- | --- |
| `.unquote()` | Strips matching surrounding `"`, `'`, or `` ` `` quotes |
| `.trim()` | Trims leading and trailing whitespace |
| `.lower()` | Converts text to lowercase |
| `.startsWith("prefix")` | Returns `true` if text starts with `"prefix"` |
| `.endsWith("suffix")` | Returns `true` if text ends with `"suffix"` |
| `.compact()` | Removes all whitespace, so `a . b` equals `a.b` |
| `.first("sep")` | Text before the first `"sep"` (whole text if absent) |
| `.last("sep")` | Text after the last `"sep"` (whole text if absent) |
| `.parts("sep")` | Number of `"sep"`-separated parts, as an integer |
| `.part("sep", n)` | The `n`-th part (0-based; negative counts from the end; empty text if out of range) |
| `.includes("text")` | Returns `true` if the text contains `"text"` anywhere |
| `.length()` | Number of characters (not bytes), as an integer |
| `.replace("from", "to")` | Replaces every `"from"` with `"to"`; `"from"` must not be empty |
| `.matches("pattern")` | Returns `true` if the whole text matches; `*` is any characters (including `/`), `?` one |
| `.resolvePath(base)` | Resolves a relative path against `base` using `/` (no filesystem access) |
| `.indent(prefix)` | Prepends `prefix` to every non-empty line, preserving blank lines and `\n`/`\r\n` |

For a dotted reference captured as `ref:(ident ("." ident)*)`, `ref.first(".")` is the root, `ref.last(".")` the
final segment, `ref.part(".", 1)` the second, and `ref.parts(".") == 3` tests its depth. Integer literals may
be negative (`-1`). The separator must not be empty.

`.indent(prefix)` prepends `prefix` to every non-empty line, leaving blank and whitespace-only lines empty and
preserving `\n` and `\r\n` line endings.

`.resolvePath(base)` treats `\` as `/`, collapses `.`, `..`, and repeated separators, preserves case, and keeps
leading `..` when a relative path escapes past the root (so it cannot match an analyzed file by accident).
Absolute paths (`/x`, `C:\x`, `\\server\share\x`) and URLs (`https://...`) ignore `base` and never become relative.
`base` accepts any expression (such as `file.dir`) in computed fields and `where`; message templates still accept
only literal arguments (plus `line_indent(...)` and `next_indent(...)`).

### `message` & `why` Templates

- Use `{name}`, `{r.field}`, or `{path.unquote()}` to insert a binding (optionally dotted) with chained string
  helper calls taking literal string or integer arguments. Method arguments are taken literally without escape
  decoding.
- In capture-backed templates (such as `forbid` `fix`, `message`, and `why`), two indentation helpers are available:
  - `line_indent(capture)` — leading `' '` / `'\t'` sequence of the line containing `capture.start`. Usable
    standalone (`{line_indent(first)}`) or as a method argument (`{text.indent(line_indent(first))}`).
  - `next_indent(capture[, "fallback"])` — leading `' '` / `'\t'` sequence of the first non-empty line below
    `capture.end` (skipping blank lines), returning `"fallback"` (default `""`) when none follows. Usable as a
    method argument (`{usings.indent(next_indent(block))}`).
  - Both fail at compile time for unknown capture names or invalid arguments, and `format()` / strict value-only
    rendering (`try_render_values`) reports an error without a capture context.
  - `line_indent` stays usable as a capture name when not followed by `(`.
- Escape literal braces with `{{` and `}}`.
- Square brackets `[` and `]` are plain literal text.
- Unknown placeholders fail at compile time with an exact source location.

## Inline Tests (`test`)

Single-file test:

```rspot
test "Flags a TODO marker." on txt """
  // TODO: clean up
""" expect NO_TODO at 1
```

Clean test (no diagnostics allowed):

```rspot
test "Allows clean text." on txt """
  All good here.
""" expect none
```

Multi-file test (for `unique` and top-level joins):

```rspot
test "Flags missing companion file." {
  file "services/auth/appsettings.json" = """
    {}
  """;
  file "services/auth/appsettings.Development.json" = """
    {}
  """;
  file "services/billing/appsettings.json" = """
    {}
  """;
  expect MISSING_DEV_SETTINGS at 1
}
```

Triple-quoted snippets are automatically dedented. Line numbers in `expect ... at <line>` are 1-based relative to
the dedented snippet.

## Inline Suppressions (`spot:ignore`)

Suppress individual diagnostics inside comments declared by `ignore comments` for a `source`:

```csharp
// spot:ignore NO_TODO -- tracked in #42
TODO();

FIXME(); // spot:ignore NO_FIXME
```

- Trailing comments (`code(); // spot:ignore RULE`) and prefix block comments (`/* spot:ignore RULE */ code()`)
  suppress findings on the same line.
- Standalone line or block comments suppress findings on the immediately following line.
- List multiple rule IDs separated by commas or spaces (`spot:ignore RULE_A, RULE_B` or `spot:ignore RULE_A RULE_B`),
  or use `*` to suppress all rules on the target line.
- Add an optional justification after `--` or `:`.
- Directives inside strings or files without `ignore comments` are ignored. Comments inside interpolated expression
  holes are inspected.
- Suppressions apply after rule evaluation across `forbid`, `for each`, `unique`, joins, `group`, and `derive` rules
  in `analyze`, `test`, and `rspot-wasm` (while `rspot parse` continues to show raw pattern matches). They cannot
  apply to unlocated `require any` findings.
- Text summaries from `rspot analyze` append `(N suppressed)` when at least one finding is suppressed.

## Baseline Files (`--write-baseline` / `--baseline`)

Adopt rSpot incrementally on existing repositories by recording accepted findings in a versioned, content-fingerprinted
baseline file:

```sh
rspot analyze rules.rspot src --write-baseline .rspot/baseline.json
rspot analyze rules.rspot src --baseline .rspot/baseline.json
```

- `--write-baseline <path>` writes deterministic JSON keyed by `(path, ruleId, fingerprint)` with occurrence `count`
  and exits `0` even when error findings are present.
- Fingerprints hash the rule ID, normalized matched text, and normalized message rather than line numbers, so shifting
  lines does not invalidate entries, while adding a new duplicate beyond `count` is still reported.
- `--baseline <path>` suppresses matching findings across `text`, `json`, `sarif`, and `html` reports and exits `1`
  only when new error findings remain.
- Text summaries append `(N baselined)` when at least one finding is suppressed by the baseline (or
  `(M suppressed, N baselined)` together with inline suppressions).
- `--baseline` and `--write-baseline` cannot be combined.

## Rule Tags & CLI Filters (`tags`, `--select`, `--ignore`, `--severity`)

Attach optional tags after `message` (and optional `why`) on any rule type (`forbid`, `for each`, `unique`, joins,
`group`, or top-level `for each`):

```rspot
error NO_EVAL
  forbid "eval" parens
  message "Avoid eval."
  why "Dynamic execution is unsafe."
  tags "security", "ci"
```

Filter reported findings from `rspot analyze`:

```sh
rspot analyze rules.rspot src --select tag:security --ignore NO_EVAL
rspot analyze rules.rspot src --severity warn
```

- `--select <list>` and `--ignore <list>` accept comma-separated rule IDs or tags; prefix with `tag:` to match tags
  only. `--ignore` takes precedence over `--select`.
- `--severity <level>` keeps findings at or above `info`, `warn` (or `warning`), or `error`.
- Exit code `1` is returned only when matching (non-filtered, non-suppressed, non-baselined) `error` findings remain.
- Empty tag names in definitions fail at parse time; duplicate tags are deduplicated in declaration order.

## Important Rules & Gotchas

- **Rule isolation & token priority:** Balanced groups (`parens`, `braces`, `brackets`) match structurally over
  flat delimiter tokens, so they coexist safely with literal `"("` / `"{"` / `"["` patterns in the same `source`.
  Exact literals (like `"foo"`) also satisfy built-in classes (like `ident`), unreferenced custom tokens, `newline`,
  and `str` are excluded when lexing a rule or fact so one rule cannot hide or split another's match, and intentional
  longer-match operator priority (`"=="` over `"="`) still applies.
- **Overlapping custom `token` definitions fail at compile time.** Two custom tokens with overlapping starting
  characters — or a custom token that can swallow a registered symbol literal (such as `:` or `.`) — are rejected
  with a compile error so rules cannot silently interfere.
- **Ignored comments are allowed between adjacent tokens.** For example, `foo /* comment */ ()` matches
  `"foo" "(" ")"`. Unknown text and ignored strings between adjacent tokens still prevent a match.
- **Evaluation errors fail loudly.** Invalid `where` predicates, failed computed fields, and missing key fields
  report explicit errors (to stderr with exit code `1` in `analyze`/`parse`/`inspect`, or as a failed test in
  `test`) instead of silently passing.
- **Flat `...` does not balance delimiters.** In `"(" ... "Justification" ... ")"`, `...` can skip right over `)`
  into the next call or attribute. Prefer balanced groups (`parens`, `braces`, `brackets`) or an explicit repeating
  pattern when adjacent constructs appear on neighboring lines.
- **Rule `excluding` goes after `forbid`**, not before it.
- **One `expect` per inline `test` block.** `expect RULE at <line>` requires exactly one diagnostic in total (any
  second diagnostic fails the test). Write separate tests if you want to assert different rules or lines.
- **`rspot parse` shows `forbid` and `fact` pattern matches.** Use `rspot inspect` for evaluated field values,
  derived facts, and cross-file traces.
- **Duplicate order is deterministic.** `unique` sorts facts by file path and byte offset, keeping the first
  occurrence and flagging subsequent duplicates.

- **Non-UTF-8 files fail loudly.** All CLI commands read definitions, baselines, and matching target files with
  strict UTF-8 (`fs::read_to_string`). A non-UTF-8 file aborts with `Cannot read '<path>': ...` and exit code `1`.
  `rspot-wasm` similarly rejects invalid UTF-8 request frames.
- **Analysis cache:** `analyze` stores per-file diagnostics and facts in `<dir>/.spot-cache/`. Definition, path,
  or content changes invalidate entries. Uniqueness, joins, `derive`, deferred cross-fact rules, `group`, and
  top-level `for each` rules run on every invocation. Only the root `.spot-cache/` directory is skipped during file
  discovery. Use `--no-cache` to bypass cache reads and writes; corrupt or unavailable cache entries fall back to
  analysis. Every run still discovers and reads matching files to check for changes.

## Lexical Presets

Use one or more distinct `preset` directives inside a `source` block to reuse bundled lexical declarations:

```rspot
source Code from "**/*.cs" {
  preset csharp
  warn USE_UTC forbid "DateTime" "." "Now" message "Use UTC."
}
```

| Preset | Included lexical conventions |
| --- | --- |
| `json` | Reusable `json_member = str ":"` pattern; strings remain visible. |
| `csharp` | Line/block comments, character literals, regular/verbatim strings, and interpolation expression holes. |
| `python` | `#` comments and single/triple-quoted strings. Formatted strings are skipped in full. |

Presets expand before lowering into inspectable declarations. Unknown or duplicate preset names fail at compile time.
See [policy language reference](site/content/language.md#lexical-presets) for details.

## WebAssembly Browser Engine

`rspot-wasm` exposes `tokenize`, `parse`, `inspect`, `inspectAll`, `plan`, inline `test`, `analyze`, and
`suppressed` through an in-memory browser API.
It includes cross-source joins, cross-file uniqueness, and bundled presets, with no CLI or terminal dependencies.
Definitions can be self-contained strings or virtual multi-file projects with an explicit entry path. Imports in
projects resolve relative to the containing file, with cycle detection and original file-local error spans.
Browser operations read only the supplied virtual files; they do not fetch imports or read the filesystem.
See [Browser Engine](browser-engine.md) for build instructions, JavaScript usage, and result models.

The [offline playground](../app/playground/README.md) provides editable definitions and multiple virtual files,
Diagnostics, Tokens, Parse Tree, Facts, and Tests views, and ZIP import/export. Its static bundle opens directly
from disk with no server or network access. Workspaces stay in memory; export a ZIP to save changes.

## Not Supported Yet

These features are **not** available in rSpot yet:

- Numeric aggregations (`min`, `max`)
