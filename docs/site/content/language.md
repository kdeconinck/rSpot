# Policy language reference

A `.rspot` definition describes file selection, lexical conventions, structural patterns, extracted records, and
rules. Use this page for exact syntax after following the [debugger lab](debugger.md).

## Imports

**When to use it:** Split a growing policy suite into reusable rule files (shared standards, language checks, and tests)
without duplicating definitions. [Try in playground →][pg-modular]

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

## Named expressions (`define`)

**When to use it:** Share small expression helpers across computed fields, `where` clauses, and `unless` conditions
without duplicating chained method calls. [Try in playground →][pg-named-expressions]

```rspot
define component_name(text) = text.lower().replace(".", "_")

source Code from "**/*.cs" {
  fact Component per file {
    component = component_name(file.dir.last("/"))
  }
}
```

- `define` is a top-level declaration taking zero or more parameters and a single expression body.
- Bodies can only reference their parameters, literals, operators, string helper methods, and other definitions — not
  fact fields, captures, templates (`format`), cross-fact queries, or pattern operators.
- Calls work in computed fields, `where` clauses (including `forbid`, `for each`, `derive`, `group`), and `unless`
  conditions. They are not supported inside `message` / `why` templates yet.
- Every call is expanded before evaluation, so `rspot plan` prints each definition and what every call expands to.
- Definitions work across `import` in any order, and files may contain only `define` declarations.
- `define` and definition names stay usable as capture, field, and fact names (only `name(...)` parses as a call).
- Compile-time errors report the exact position for duplicate names, collisions with built-in functions (`count`,
  `sum`, `lookup`, `format`, `resolve`, `item`, `item_count`, `has_comment`), reserved expression names (`exists`,
  `all`, `any`, `none`, `in`, `not`, `true`, `false`) used as definition or parameter names, duplicate parameters,
  unknown names in
  the body, unknown definitions, wrong argument counts, and direct or indirect recursion. Errors caused by arguments
  point to the argument itself.

## Sources and file selection

**When to use it:** Scan different file types in separate passes and keep build artifacts, generated code, or test
folders out of noisy rules. [Try in playground →][pg-exclude-generated] ·
[Named file sets →][pg-file-sets]

A `.rspot` file can contain one or more `source` blocks. Each `source` scans matching files in a single pass:

```rspot
source CSharp from "**/*.cs" excluding "**/obj/**", "**/bin/**", "**/Generated/**" {
  // rules, tokens, patterns, facts, ignores...
}
```

You can also name reusable glob lists at the top level with `files`:

```rspot
files ProductionCode = "**/*.cs" excluding "**/*Tests/**", "**/*.Tests.*/**", "**/obj/**", "**/bin/**"

source Code from ProductionCode {
  // scans ProductionCode
}

source Api from ProductionCode excluding "**/Generated/**" {
  // scans ProductionCode and also excludes "**/Generated/**"
}
```

- `files` is a top-level declaration with the same comma-separated include and `excluding` glob lists as `source`.
- A `source` uses either one named file set or literal globs (never both in the same `from` list). Its own `excluding`
  globs are appended to the set's exclusions.
- Named file sets are replaced with their globs before file discovery; `rspot plan` prints each file set declaration
  along with the set name and resolved globs on every referencing source.
- File sets work across `import` in any order, and files may contain only `files` declarations.
- `files` stays usable as a capture, field, and fact name.
- Compile-time errors report exact positions for duplicate file set names and unknown file set references.
- You can list multiple comma-separated globs in both `from` and `excluding`.
- Individual rules can also exclude files with `excluding "<glob>"` placed **after** `forbid` (or `unique` /
  `for each`).
- Supported glob syntax (paths normalized to `/`):
  - `**` — matches zero or more directories
  - `*` — matches any characters within one path segment
  - `?` — matches any single character
- Symlinked files and directories are skipped during directory walks.

## Comments and strings

**When to use it:** Stop prose inside comments or string literals from causing false positives while still checking
code inside interpolated holes (`$"...{expr}"` or `` `...${expr}` ``). [Try in playground →][pg-ignore-strings]

Inside a `source` block:

```rspot
ignore comments "//", "#", "/*".."*/" except "///", "/**".."*/"
ignore strings "\"", "@\"".."\"" except "$\"".."{"
```

- Single-string markers (`"//"`, `"#"`) skip until the end of the line (or end of file).
- Paired markers (`"/*".."*/"`) skip until the closing marker (or end of file).
- `except` on `ignore comments` keeps matching documentation comments visible as whole `doc_comment` tokens.
- String escaping depends on the delimiter: paired delimiters (e.g. `@"`..`"`) use doubled closing quotes (`""`) only,
  single delimiters other than backticks use backslash escapes (`\"`) only, and backtick strings (`` ` ``) have no
  escape handling.
- `except "<prefix>".."<open>"` pauses skipping inside interpolated expressions (such as C# `$"...{expr}"` or
  JavaScript `` `...${expr}` ``) so code inside the holes is still analyzed. Interpolation strings always use
  backslash escaping (even for verbatim interpolated prefixes like `$@"`).
- When a pattern in the same `source` uses the built-in `str` token, plain `"..."` strings are still emitted as
  `str` tokens instead of being skipped — so rules can capture string values while comments and verbatim strings
  remain skipped.

## Tokens and patterns

Inside a `source` block, you can mix inline literals with built-in classes, custom tokens, and reusable patterns.

### Inline Literals & Word Boundaries

- Exact text in double quotes: `"TODO"`, `"console"`, `"."`, `"=="`.
- Longest match always wins (`"=="` beats `"="`).
- Alphanumeric literals obey word boundaries automatically (`"if"` never matches inside `iff`).

### Built-In Token Classes

**When to use it:** Match structured code shapes (identifiers, numbers, strings, line breaks, and balanced `()`, `{}`,
`[]`) without writing character-level regexes. [Try in playground →][pg-timeout-limits]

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

**When to use it:** Match lexical formats that built-in tokens do not cover, such as hardcoded hexadecimal secrets,
version strings, or single-line text. [Try in playground →][pg-hex-secrets]

```rspot
token hex = '0' 'x' ('0'..'9' | 'a'..'f' | 'A'..'F')+
token line_text = (~'\n')*
```

Supports single characters (`'a'`), character ranges (`'a'..'z'`), negation (`~'\n'`), alternation (`|`),
parenthesized grouping, and quantifiers (`?`, `*`, `+`).

### Pattern Combinators & Captures

| Feature | Example | Notes | Playground |
| --- | --- | --- | --- |
| Sequence | `"console" "." "log"` | Tokens in order, skipping whitespace | [Try it →][pg-routes] |
| Alternation | `"MapGet" \| "MapPost"` | First succeeding branch | [Try it →][pg-nested-calls] |
| Grouping | `("A" \| "B")` | Groups alternation or quantifiers | [Try it →][pg-nested-calls] |
| Optional | `str?` | Zero or one | [Try it →][pg-nested-calls] |
| Zero or more | `("." ident parens)*` | Repeats with backtracking | [Try it →][pg-routes] |
| One or more | `ident+` | One or more (custom token `+` shown) | [Try it →][pg-hex-secrets] |
| Flat skip | `"(" ... ")"` | Flat skip to anchor (not balanced) | [Try it →][pg-shell-true] |
| Lookahead | `[not] followed by "if"` | Zero-width forward; no captures | [Try it →][pg-unclosed-files] |
| Lookbehind | `[not] preceded by "unsafe"` | Zero-width backward; no captures | [Try it →][pg-unclosed-files] |
| Named capture | `name:ident`, `args:parens` | Span for `where`, templates, `fact` | [Try it →][pg-report] |
| Reusable pattern | `pattern verb = "GET" \| "POST"` | Local or top-level; cycle-safe | [Try →][pg-nested-calls] |

If a named capture appears in only *some* branches of an alternation (`(a:ident | "none")`), rSpot reports a
compile-time error so messages and conditions can never read an unbound variable.

## Rules and severities

Every rule begins with a severity level:

- `error` — causes `rspot analyze` to exit with code `1`
- `warn` — reported, exits `0` (unless an error also occurs)
- `info` — informational finding, exits `0`

Supported rule forms:

### 1. `forbid` (pattern match inside one file)

**When to use it:** Flag a self-contained banned pattern inside one file without storing cross-file records. Add a
nested `match` to inspect inside balanced delimiters, or `report <capture>` to underline only the offending token.
[First rule →][pg-todo] · [Nested `match` →][pg-empty-justifications] · [`report` →][pg-report]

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
instead of the whole match. Tokens before or after it still have to match but are not underlined:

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

#### Automatic fixes (`fix`)

`forbid` rules can attach a single safe edit after `message` (and optional `why`), before optional `tags`:

```rspot
warn USE_MAP_GET
  forbid "app" "." verb:ident
  where verb == "Get"
  report verb
  message "Use MapGet instead of '{verb}'."
  why "Standardize route registration calls."
  fix "MapGet"
  tags "style"
```

Supported forms (with `fix`, `delete`, `before`, `after`, and `with` as contextual keywords):

| Form | Effect |
| --- | --- |
| `fix "<template>"` | Replaces the diagnostic span (`report` if set, else the whole match). |
| `fix <capture> with "<template>"` | Replaces the named capture span. |
| `fix before [<capture>] "<template>"` | Inserts immediately before the target span. |
| `fix after [<capture>] "<template>"` | Inserts immediately after the target span. |
| `fix delete [<capture>]` | Deletes the target span. |

Templates reuse `message` interpolation (`{capture}` and chained string helpers), stay strictly literal with no
automatic indentation (use `.indent(prefix)` with `line_indent(capture)` or `next_indent(capture[, fallback])` to
match existing indentation), decode `\n`, `\r`, `\t`, `\\`, and `\"`, and accept dedented `"""..."""` strings.
Target captures and placeholders must be guaranteed bound on every match. Apply fixes with `rspot analyze --fix`;
default runs never modify files. `rspot plan` prints each lowered `fix:` clause.

### 2. `fact` & `for each` (structured extraction + rules)

**When to use it:** Extract named records once when you need computed flags, duplicate detection, counts, or joins
with other files instead of a one-off `forbid` match. [Try in playground →][pg-routes]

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

**When to use `start` / `end`:** Compare fact order on the same line numerically — text `span` sorts `"7..14"` after
`"15..24"`, whereas integer `start` compares `7 < 15`. [Try in playground →][pg-same-line-order]

Computed fields can read `file.path`, `file.dir`, `file.name`, and `file.ext`, for example to derive a join key:

```rspot
fact Settings match "settings" braces {
  project = file.dir.first("/workspaces")
}
```

Computed fields on `fact` and `derive` rules (and `where` clauses on `derive` and top-level `for each` rules) can
also query other facts across files and sources using join relations (`matching ... on (...)`, `within`, `before`,
`after`, `same line as`, `adjacent to`):

**When to use cross-fact expressions:** Enrich each fact with metadata from another file (like owner, doc count, peer
weight total, or expanded config values) without materializing a separate `derive` set.
[`exists` / `count` / `lookup` →][pg-enrich-endpoints] · [`sum` →][pg-pool-weights] ·
[`resolve` →][pg-expand-placeholders]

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
  facts (`0` when none match; non-integer values and overflow fail with an evaluation error). Excludes self when both
  sides refer to the same `Source.Fact`, like `count`. `sum` remains usable as a capture name when not followed by
  `(`.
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
- When both sides refer to the same `Source.Fact`, a fact never matches itself. Cross-fact computed fields cannot
  use scoped pattern operators (`contains`, `count(target, pattern)`, `all`/`any`/`none`, `item`, `item_count`).
  Single-file `rspot inspect` evaluates local computed fields only.

A `fact` can also end with a nested `match` on its last balanced group. One fact is extracted per inner match, with
the outer and inner captures as fields:

**When to use nested `match`:** Emit one record per entry inside a balanced config object or attribute list (such as
JSON feature flags) without matching outside that block. [Try in playground →][pg-empty-justifications]

```rspot
fact Override match "\"feature_flags\"" ":" braces match (key:str ":")
```

Use `per file` instead of `match <pattern>` to emit exactly one fact for every matching file — including empty files
and files containing only ignored comments — anchored at line `1` with an empty span (`0..0`):

**When to use `per file`:** Verify that companion files exist (such as a `README.md` per service or a repo-level
`LICENSE`) even when the file has no tokens to match. [Try in playground →][pg-per-file-facts]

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

**When to use it:** Catch duplicate declarations across files in the same directory or repo, such as repeated rule
names, route registrations, or config keys. [Try in playground →][pg-duplicate-rules]

```rspot
error DUPLICATE_RULE
  unique Rule by (file.dir, name)
  message "Duplicate rule '{name}' in package '{file.dir}'."
```

Keys can be captured fields, computed fields, or dotted metadata fields like `file.dir`. `message` and `why` templates
on `unique` rules can only reference fields listed in `by (...)`.

### 4. Top-level Joins (`require` / `forbid matching`)

**When to use it:** Use `require matching` when every fact needs a counterpart (companion config files, used imports).
Use `forbid matching` to block references listed in a central deprecation or denylist file.
[Companion config →][pg-config] · [Unused imports →][pg-unused-imports] · [Non-key message fields →][pg-env-var-reads] ·
[Denylist →][pg-deprecated-helpers]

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

**When to use positional relations:** Enforce containment (`within`), declaration order (`before`/`after`), or line
proximity (`same line as`/`adjacent to`) between two constructs in the same file.

| Relation | Matches when (same `file.path`) | Playground |
| --- | --- | --- |
| `within <Right>` | `right.span.start <= left.span.start && left.span.end <= right.span.end` | [Try it →][pg-allow] |
| `before <Right>` | `left.span.end <= right.span.start` | [Try it →][pg-order] |
| `after <Right>` | `right.span.end <= left.span.start` | [Try it →][pg-order] |
| `same line as <Right>` | `left.line <= right.end_line && right.line <= left.end_line` | [Try it →][pg-line] |
| `adjacent to <Right>` | `left.end_line + 1 == right.line` or `right.end_line + 1 == left.line` | [Try it →][pg-line] |

```rspot
info SHARED_IN_ALLOW
  forbid Rego.SharedUse within Rego.AllowRule
  message "shared.{name} used inside '{parent.name}' (line {line})."
```

For `forbid ... within`, templates and `unless` conditions can also read fields and metadata of the innermost
enclosing right fact via `parent.<field>` (not available on `require ... within`, where no container matched). When
both sides refer to the same `Source.Fact`, a fact never matches itself.

Add `unless` clauses before `message` to skip left facts. `unless <expr>` skips a left fact when the condition over
its fields (bare names, plus `file.*`, `line`, `end_line`, `span`, and `parent.*` for `forbid ... within`) holds;
`unless matching Source.Fact on (keys)` and any positional form (`unless within`, `unless before`, `unless after`,
`unless same line as`, `unless adjacent to`) skip it when a matching right fact exists. A left fact matching any
`unless` clause is skipped, for `require` and `forbid` alike:

**When to use `unless`:** Carve out narrow, explicit waivers on join rules (such as `OPTIONS` routes, waiver files, or
generated blocks) without weakening the rule for everything else. [Try in playground →][pg-rule-exemptions]

```rspot
error UNDOCUMENTED
  require Api.Endpoint matching Docs.Doc on (verb, path)
  unless verb == "OPTIONS"
  unless matching Waivers.Waiver on (path)
  unless within Api.GeneratedBlock
  message "{verb} {path} is not documented."
```

### 5. Top-level Grouping & Counting (`group ... by (...)`)

**When to use it:** Enforce quotas, minimum coverage, or numeric totals per folder, service, or composite key — such
as 1–2 allow rules per package or traffic weights summing to 100.
[`count()` →][pg-package-quotas] · [`sum()` →][pg-pool-weights]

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
  integers or strict integer capture strings; any non-integer value or overflow fails with an evaluation error at the
  offending fact's location.
- Every `by (...)` key field must exist on both the target fact and every counted `Source.Fact`.
- `where` is required on `group` rules. `count(target, <pattern>)` and `contains` cannot be used inside `group`.
- `message` and `why` templates can use group key fields, representative fact metadata (`file.*`, `line`, `end_line`,
  `span`), `{count}` (when no key field is named `count`), `{count()}`, any `{count(Source.Fact)}`, and any
  `{sum(<field>)}` used in `where`.

### 6. Repository-level Presence (`require any`)

**When to use it:** Ensure at least one required artifact exists somewhere in the repository (such as a `LICENSE`,
`SECURITY.md`, or CI workflow), reporting once under `Repository` when missing. [Try in playground →][pg-require-any]

Placed **outside** `source` blocks to report once when a fact has zero instances across the repository:

```rspot
error MISSING_LICENSE
  require any License.File
  message "The repository has no LICENSE file."
  why "Every repository must declare a license."
  tags "compliance"
```

- Pairs naturally with `fact File per file` so even an empty file satisfies the check.
- Also accepts derived `Source.Fact` targets.
- Emits an unlocated repository-level finding: text and HTML group it under `Repository`, JSON uses `null` location
  fields, SARIF omits `locations`, and GitHub output omits `file`/`line`/`endLine`.
- `message` and `why` cannot reference fact fields (only literal text and `{{`/`}}` escapes); placeholders are
  rejected at compile time.
- Baselines, tags, `--select`, `--ignore`, and `--severity` all apply. Inline `spot:ignore` suppressions cannot
  apply because there is no source file or line.
- Inline tests assert it with `expect RULE` (without `at <line>`).

### 7. Derived Joins & Fact Chaining (`derive`, `left join`, top-level `for each`)

**When to use it:** Use `join` to chain 3+ sources into a reusable fact set (e.g., route → handler → service). Use
`left join` when unmatched left rows must stay visible so you can flag missing targets with `!<alias>.matched`.
[`join` →][pg-route-to-service] · [`left join` →][pg-missing-handlers]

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
- `on (...)` accepts shorthand `key` or `left_key == right_key` pairs, including dotted field names.
- `as <alias>` prefixes right-hand fields as `<alias>.<field>` (plus metadata) and sets `<alias>.matched` to `true`
  or `false`; omitting `as` defaults the alias to `right`. Alias `file` is rejected because it conflicts with
  implicit `file.*` metadata. Unmatched `left join` rows default missing right-hand `line`/`end_line`/`start`/`end` to
  `0` and other fields (including booleans) to `""`.
- Left-hand fields and metadata carry through unchanged, so diagnostics anchor on the originating left fact.
- Optional `where <expr>` filters rows before optional `{ field = expr }` computed fields are evaluated. Derived
  facts cannot use scoped pattern operators (`contains`, `count(target, pattern)`, `all`/`any`/`none`, `item`,
  `item_count`) or group `count()`.
- `derive` rules run in topological order regardless of declaration order; cycles, duplicate outputs, conflicts with
  source facts, and colliding aliases fail at compile time.
- Derived facts work in downstream `derive`, `require` / `forbid` joins, `unless`, `group ... by (...)`, and
  top-level `for each <var> in <Source>.<Fact>` rules.

Use `transitive` to compute cycle-safe reachability (1+ hops) over a fact set for cycle detection and indirect layer
violations:

**When to use `transitive`:** Find circular dependencies, forbidden indirect imports across layers (e.g., domain →
application → infra), or multi-hop ownership chains. [Try in playground →][pg-circular-deps]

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

**When to use `union`:** Merge identically shaped records from different languages or layers (such as C#, Rego, and
Terraform permissions) so a single `group`, `unique`, or `for each` rule covers them all.
[Try in playground →][pg-union-permissions]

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

## Expressions and templates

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
- Scoped pattern counting: `count(target, <pattern>)` counts non-overlapping matches of `<pattern>` inside a capture
  or fact field as an integer, stripping outer `()`/`{}`/`[]` and honoring `ignore comments` / `ignore strings`.
  Works in `forbid` and `for each` `where` clauses and computed `fact` fields. Named and recursive `pattern`
  declarations are supported via each sub-pattern's own local token and pattern tables; unknown captures fail at
  compile time.
- Balanced-group iteration & indexing (honoring nested delimiters, ignored comments, ignored strings, and
  interpolations after stripping outer `()`/`{}`/`[]`):
  - `all <var> in <target> by "<sep>" (<expr>)`, `any <var> in <target> by "<sep>" (<expr>)`, and
    `none <var> in <target> by "<sep>" (<expr>)` evaluate `<expr>` over each non-empty top-level item.
  - `item(<target>, "<sep>", <index>)` returns the 0-based top-level item (negative counts from the end; `""` if
    out of range).
  - `item_count(<target>, "<sep>")` returns the count of non-empty top-level items as an integer.
- Pattern-match quantifiers (non-overlapping matches inside `<target>`, stripping outer delimiters):
  - `all|any|none <var> in <target> matching (<pattern>) (<expr>)` binds `<var>` to each matched slice and any
    guaranteed named capture `<cap>` inside `<pattern>` to `<var>.<cap>`.
- Comment inspection: `has_comment(<target>)` returns `true` when `<target>` contains a comment matching the
  source's `ignore comments` rules (while honoring `ignore strings` and interpolation holes), returning `false` when
  none are declared. `has_comment` stays usable as a capture name when not followed by `(`.
- Cross-fact lookup & expansion: `exists`, `count(<relation> ...)`, `sum(<relation> ..., field)`, `lookup(...)`,
  and bounded `resolve(...)` (see [`fact` & `for each`](#2-fact-for-each-structured-extraction-rules)). `format`,
  `resolve`, `sum`, and `has_comment` remain valid capture names when not followed by `(`.
- Group aggregation (in `group` rule `where` clauses only): `count()`, `count(Source.Fact)`, and `sum(field)`.

Precedence (highest to lowest):

1. Method calls (`.method(...)`) and parenthesized sub-expressions
2. Unary negation (`!`)
3. Addition, subtraction, and string concatenation (`+`, `-`)
4. Comparisons (`==`, `!=`, `<`, `<=`, `>`, `>=`), `in` / `not in`, and `contains` / `does not contain`
5. Logical AND (`&&`)
6. Logical OR (`||`)

#### Operator Use-Cases and Playground Examples

Choose the right operator for the task:

- **Equality vs sets:** Use `==` / `!=` for one value; use `in` / `not in` for allowlists and denylists.
- **Presence vs count vs substring:** Use `contains` for a token pattern inside a capture, `count(target, <pattern>)`
  when you need a threshold, and `.includes("...")` for plain text inside a string.
- **Templates vs expansion:** Use `format()` for known local fields; use `resolve()` to expand nested `${var}`
  placeholders from another source.
- **Group vs peer totals:** Use `sum(field)` inside `group ... by` for a bucket total; use `sum(<relation>, field)` on
  a fact to total matching peers (excluding itself).
- **Inline lookup vs `derive`:** Use `lookup()` to attach one field without creating a new fact set; use
  `derive ... join` / `left join` to chain multiple hops or keep unmatched rows for downstream rules.

| Operator | When to use it | Playground |
| --- | --- | --- |
| `==` | Require or ban one exact value (e.g., flag `env = "dev"` in prod). | [Try it →][pg-comparisons] |
| `!=` | Enforce a single required value (e.g., require `mode = "strict"`). | [Try it →][pg-comparisons] |
| `<` | Enforce a numeric floor (e.g., flag `retries < 1`, even `000`). | [Try it →][pg-comparisons] |
| `<=` | Catch values at or below a minimum (e.g., `backoff_ms <= 50`). | [Try it →][pg-comparisons] |
| `>` | Enforce a numeric ceiling (e.g., flag `timeout_ms > 5000`). | [Try it →][pg-comparisons] |
| `>=` | Catch values at or above a limit (e.g., `workers >= 64`). | [Try it →][pg-comparisons] |
| `+` (integers) | Add integer counts or offsets (e.g., `(end_line - line) + 1`). | [Try it →][pg-block-length] |
| `-` (integers) | Measure span sizes or deltas (e.g., `r.end_line - r.line > 5`). | [Try it →][pg-block-length] |
| `+` (strings) | Concatenate labels from captures (`verb + " " + path.unquote()`). | [Try it →][pg-route-labels] |
| `format(...)` | Build templated values while keeping plain `{id}` strings literal. | [Try it →][pg-route-labels] |
| `!` | Invert a check (e.g., flag routes missing `.RequireAuth()`). | [Try it →][pg-booleans] |
| `&&` | Require all conditions (e.g., sensitive path AND missing auth). | [Try it →][pg-booleans] |
| `\|\|` | Match any condition (e.g., `/admin` OR `/internal` prefixes). | [Try it →][pg-booleans] |
| `in (...)` | Block values on a denylist (e.g., `trace`/`debug` log levels). | [Try it →][pg-allowed-regions] |
| `not in (...)` | Restrict values to an allowlist (e.g., approved cloud regions). | [Try it →][pg-allowed-regions] |
| `contains` | Verify a capture contains a token pattern (`CancellationToken`). | [Try it →][pg-async-without-await] |
| `does not contain` | Flag captures missing a required token (`.WithTags(`). | [Try it →][pg-routes] |
| `count(target, <pattern>)` | Cap or require pattern hits (`await`, `if`). | [Try it →][pg-async-without-await] |
| `all <var> in <t> by "<sep>"` | Ensure every top-level item passes. | [Try it →][pg-method-parameters] |
| `any <var> in <t> by "<sep>"` | Flag lists with a banned item (`object`). | [Try it →][pg-method-parameters] |
| `none <var> in <t> by "<sep>"` | Ban matching items in a list (`rawsql`). | [Try it →][pg-method-parameters] |
| `item(<t>, "<sep>", index)` | Read first (`0`) or last (`-1`) item. | [Try it →][pg-method-parameters] |
| `item_count(<t>, "<sep>")` | Limit list size ignoring nested `<>`/`()`. | [Try it →][pg-method-parameters] |
| `exists <relation> ...` | Cross-file boolean (route has `Docs.Doc`). | [Try it →][pg-enrich-endpoints] |
| `count(<relation> ...)` | Count related records (docs per route). | [Try it →][pg-enrich-endpoints] |
| `sum(<relation> ..., field)` | Sum peer integers excluding self. | [Try it →][pg-pool-weights] |
| `lookup(<relation> ..., field)` | Fetch one related field (owning team). | [Try it →][pg-enrich-endpoints] |
| `resolve(...)` | Expand nested `${env}` / `${host}` config placeholders. | [Try it →][pg-expand-placeholders] |
| `count()` | Limit bucket size in `group ... by` (max allows per dir). | [Try it →][pg-package-quotas] |
| `count(Source.Fact)` | Count another fact type per group (zero allows in package). | [Try it →][pg-package-quotas] |
| `sum(field)` | Enforce an exact group total (backend weights sum to `100`). | [Try it →][pg-pool-weights] |

### String Helper Methods

| Method | Behavior | When to use it | Playground |
| --- | --- | --- | --- |
| `.unquote()` | Strips matching `"`, `'`, or `` ` `` | Strip JSON quotes | [Try it →][pg-endpoint-naming] |
| `.trim()` | Trims surrounding whitespace | Clean keys and params | [Try it →][pg-endpoint-naming] |
| `.lower()` | Converts text to lowercase | Case-insensitive checks | [Try it →][pg-endpoint-naming] |
| `.startsWith("p")` | True if text starts with `"p"` | Match `object ` params | [Try it →][pg-method-parameters] |
| `.endsWith("s")` | True if text ends with `"s"` | Flag trailing `/` URLs | [Try it →][pg-endpoint-naming] |
| `.compact()` | Removes whitespace | Match empty `[]`/`{}` | [Try it →][pg-timeout-limits] |
| `.first("sep")` | Text before first separator | Extract key domain | [Try it →][pg-endpoint-naming] |
| `.last("sep")` | Text after last separator | Extract key action | [Try it →][pg-endpoint-naming] |
| `.parts("sep")` | Counts delimited segments | Require 3-part keys | [Try it →][pg-endpoint-naming] |
| `.part("sep", n)` | `n`-th part (negative from end) | Read middle/last part | [Try it →][pg-endpoint-naming] |
| `.includes("t")` | True if `"t"` appears anywhere | Detect `rawsql` params | [Try it →][pg-method-parameters] |
| `.length()` | Character count (not bytes) | Report URL length | [Try it →][pg-endpoint-naming] |
| `.replace("a", "b")` | Replaces `"a"` with `"b"` | Suggest `https://` fix | [Try it →][pg-endpoint-naming] |
| `.matches("pat")` | Glob match (`*` incl. `/`, `?`) | Require `https://*` | [Try it →][pg-endpoint-naming] |
| `.resolvePath(base)` | Resolves path vs `base` with `/` | Resolve `../mods/m.t` | [Try it →][pg-resolve-path] |
| `.indent(prefix)` | Prepends `prefix` to non-empty lines | Match surrounding indent in `fix` | [Try it →][pg-indent] |

For a capture such as `ref:(ident ("." ident)*)`, `ref.compact()` removes spacing around dots before comparisons.
`ref.first(".")`, `ref.last(".")`, `ref.part(".", 1)`, and `ref.parts(".")` expose its segments. Integer literals
may be negative (`-1`). Separators must not be empty.

`.indent(prefix)` prepends `prefix` to every non-empty line, leaving blank and whitespace-only lines empty and
preserving `\n` and `\r\n` line endings.

`.resolvePath(base)` treats `\` as `/`, collapses `.`, `..`, and repeated separators, preserves case, and keeps
leading `..` when a relative path escapes past the root (so it cannot match an analyzed file by accident).
Absolute paths (`/x`, `C:\x`, `\\server\share\x`) and URLs (`https://...`) ignore `base` and never become relative.
`base` accepts any expression (such as `file.dir`) in computed fields and `where`; message templates still accept
only literal arguments (plus `line_indent(...)` and `next_indent(...)`).


- **Use `doc_comment`:** Pair `ignore comments "//" except "///"` with `doc_comment` when documentation comments must
  be validated separately from ordinary comments. See [Part 2 of the tutorial](tutorial-02-lexical-surface.md).

### `message` & `why` Templates

**When to use it:** Insert captured values, cleaned fields, or escaped literal `{braces}` (`{{`/`}}`) so diagnostics
explain what failed and how to fix it. [Try in playground →][pg-route-labels]

- Use `{name}`, `{r.field}`, or `{path.unquote()}` to insert a binding (optionally dotted) with chained string
  helper calls taking literal string or integer arguments. Method arguments are taken literally without escape
  decoding.
- In capture-backed templates (such as `forbid` `fix`, `message`, and `why`), two indentation helpers are available:
  - `line_indent(capture)` — leading horizontal whitespace (`' '` / `'\t'`) of the line containing `capture.start`.
    Usable both standalone (`{line_indent(first)}`) and as a method argument (`{text.indent(line_indent(first))}`).
  - `next_indent(capture[, "fallback"])` — leading horizontal whitespace (`' '` / `'\t'`) of the first non-empty
    line below `capture.end` (skipping blank lines), returning `"fallback"` (default `""`) when none follows. Usable
    as a method argument (`{usings.indent(next_indent(block))}`).
  - Both fail at compile time for unknown capture names or invalid arguments, and `format()` / value-only rendering
    (`try_render_values`) reports an error when called without a capture context.
  - `line_indent` remains usable as a capture name when not followed by `(`.
- Escape literal braces with `{{` and `}}`.
- Square brackets `[` and `]` are plain literal text.
- Unknown placeholders fail at compile time with an exact source location.

## Inline tests

**When to use it:** Keep positive, negative, and edge-case fixtures right next to your rules so every policy edit is
regression-tested with `rspot test`. [Try in playground →][pg-todo]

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
the dedented snippet. For repository-level rules (`require any`), omit `at <line>` and write `expect RULE`.

## Inline suppressions (`spot:ignore`)

**When to use it:** Approve a reviewed, one-off exception right beside the offending line with a reason or ticket ID
instead of weakening the rule globally. [Try in playground →][pg-inline-suppressions]

Suppress individual diagnostics inside comments declared by `ignore comments` for a `source`:

```csharp
// spot:ignore NO_TODO -- tracked in #42
TODO();

FIXME(); // spot:ignore NO_FIXME
```

- Trailing comments and prefix block comments suppress findings on the same line.
- Standalone line or block comments suppress findings on the immediately following line.
- List multiple rule IDs separated by commas or spaces (`spot:ignore RULE_A, RULE_B` or `spot:ignore RULE_A RULE_B`),
  or use `*` to suppress all rules on that line.
- Add an optional reason after `--` or `:`.
- Directives inside strings or files without `ignore comments` are ignored; comments inside interpolated expression
  holes are still inspected.
- Suppressions apply across `forbid`, `for each`, `unique`, joins, `group`, and `derive` rules in `analyze`, `test`,
  and the browser engine. Use `rspot analyze --show-suppressed` to list suppressed findings and reasons in text
  output. Inline suppressions cannot apply to unlocated `require any` findings. `rspot parse` continues to show
  raw pattern matches.

## Rule tags

**When to use it:** Group rules by concern (such as `"security"`, `"ci"`, or `"style"`) so CI jobs can run subsets
with `--select`, `--ignore`, and `--severity`. [Try in playground →][pg-rule-tags]

Attach optional comma-separated string tags after `message` (and optional `why`) on any rule type (`forbid`,
`for each`, `unique`, joins, `group`, or top-level `for each`):

```rspot
error NO_EVAL
  forbid "eval" parens
  message "Avoid eval."
  why "Dynamic execution is unsafe."
  tags "security", "ci"
```

Empty tag names fail at parse time, and duplicate tags on the same rule are deduplicated in declaration order. Use
`--select`, `--ignore`, and `--severity` on `rspot analyze` to filter runs by rule ID, tag, or minimum severity.

## Matching boundaries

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

- **Analysis cache:** `analyze` stores per-file diagnostics and facts in `<dir>/.spot-cache/`. Definition, path,
  or content changes invalidate entries. Uniqueness, joins, `derive`, deferred cross-fact rules, `group`, and
  top-level `for each` rules run on every invocation. Only the root `.spot-cache/` directory is skipped during file
  discovery. Use `--no-cache` to bypass cache reads and writes; corrupt or unavailable cache entries fall back to
  analysis. Every run still discovers and reads matching files to check for changes.

## Lexical presets

**When to use it:** Reuse ready-made comment and string rules for C#, JSON, or Python instead of repeating `ignore`
directives in every `source` block. [Try in playground →][pg-presets]

Use one or more distinct presets inside a source to reuse bundled declarations:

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

Presets expand before lowering into inspectable declarations. They preserve the source name, globs, and rules;
additional declarations are additive. Unknown or repeated preset names report the directive location.
These are lexical conventions rather than full grammars. C# raw strings and Python raw-string escape semantics are
not modeled. Adapt the [bundled sources](https://github.com/kdeconinck/rSpot/tree/main/app/crates/rspot-core/presets)
when your input needs a different boundary.

[pg-allow]: playground/?example=helpers_in_allow
[pg-allowed-regions]: playground/?example=allowed_regions
[pg-async-without-await]: playground/?example=async_without_await
[pg-block-length]: playground/?example=block_length
[pg-booleans]: playground/?example=booleans
[pg-circular-deps]: playground/?example=circular_deps
[pg-comparisons]: playground/?example=comparisons
[pg-config]: playground/?example=config
[pg-deprecated-helpers]: playground/?example=deprecated_helpers
[pg-duplicate-rules]: playground/?example=duplicate_rules
[pg-empty-justifications]: playground/?example=empty_justifications
[pg-endpoint-naming]: playground/?example=endpoint_naming
[pg-enrich-endpoints]: playground/?example=enrich_endpoints
[pg-env-var-reads]: playground/?example=env_var_reads
[pg-exclude-generated]: playground/?example=exclude_generated
[pg-expand-placeholders]: playground/?example=expand_placeholders
[pg-file-sets]: playground/?example=file_sets
[pg-hex-secrets]: playground/?example=hex_secrets
[pg-ignore-strings]: playground/?example=ignore_strings
[pg-inline-suppressions]: playground/?example=inline_suppressions
[pg-line]: playground/?example=audit_annotations
[pg-method-parameters]: playground/?example=method_parameters
[pg-missing-handlers]: playground/?example=missing_handlers
[pg-modular]: playground/?example=modular
[pg-named-expressions]: playground/?example=named_expressions
[pg-nested-calls]: playground/?example=nested_calls
[pg-order]: playground/?example=declaration_order
[pg-package-quotas]: playground/?example=package_quotas
[pg-per-file-facts]: playground/?example=per_file_facts
[pg-pool-weights]: playground/?example=pool_weights
[pg-presets]: playground/?example=presets
[pg-report]: playground/?example=highlight_offender
[pg-require-any]: playground/?example=require_any
[pg-resolve-path]: playground/?example=resolve_path
[pg-route-labels]: playground/?example=route_labels
[pg-route-to-service]: playground/?example=route_to_service
[pg-routes]: playground/?example=routes
[pg-rule-exemptions]: playground/?example=rule_exemptions
[pg-rule-tags]: playground/?example=rule_tags
[pg-same-line-order]: playground/?example=same_line_order
[pg-shell-true]: playground/?example=shell_true
[pg-indent]: playground/?example=shipguard_part_11
[pg-timeout-limits]: playground/?example=timeout_limits
[pg-todo]: playground/?example=todo
[pg-unclosed-files]: playground/?example=unclosed_files
[pg-union-permissions]: playground/?example=union_permissions
[pg-unused-imports]: playground/?example=unused_imports
