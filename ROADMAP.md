# rSpot Roadmap

A fast, dependency-light, multi-language static analysis engine written in Rust. Zero compiler or AST dependencies,
single-pass skipping parsing, cross-file joins, and built-in tests.

## How to Use This Roadmap

- **Micro-phases:** every phase is a single small PR (roughly 2-5 minutes to review).
- **Real value every time:** no empty placeholder structs or empty crates — every phase ships with tests proving
  new behavior works.
- **Reusable crates:** keep independent concerns in small workspace crates so `rspot-core` stays free of terminal
  and CLI code (keeping the future WASM build minimal) and UI/CLI crates stay reusable across projects.
- **Fast path to end-to-end:** reach a working binary catching a real pattern (`forbid "TODO"`) as early as possible.
- **Hand-written core:** zero heavy parser-generator or CLI-framework dependencies; ID-indexed tables and zero-copy
  `&str`/`&[u8]`.

## Workspace Architecture

```text
rspot-ansi    (zero deps: ANSI colors/styles, TTY/NO_COLOR detection, visible width)
rspot-output  (rspot-ansi: vertically aligned tables, trees, indented blocks)
rspot-cmd     (rspot-ansi, rspot-output: commands, subcommands, args, flags, help)
rspot-core    (zero UI deps: sources, lexers, parser, IR, facts, queries, tests)
rspot-cli     (rspot-core, rspot-cmd, rspot-output, rspot-ansi)
rspot-wasm    (rspot-core only — added in Phase 63)
```

## Target Syntax

```rspot
source txt from "**/*.txt" {
  warn NO_TODO
    forbid "TODO"
    message "Remove TODO."
}
```

Key properties the language grows into:

- One `source` block per language (single parse pass per file set).
- Inline literals with automatic word-boundary and longest-match lexing.
- Direct intent (`forbid`, `match`, `require`, `unique`).
- Implicit `file.path`, `file.dir`, `file.name`, `file.ext`, `line`, and `span` on every match and fact.
- Explicit `ignore comments` / `ignore strings` protection (never stripped by optimizers).
- Explicit balanced delimiters (`parens`, `braces`, `brackets`) and flat `...` skip.
- `{expr}` interpolation in `message` and `why` (`{{`/`}}` escapes; square brackets stay literal text).
- Built-in `test` blocks alongside rules.

---

## Group A — Core Foundation (`rspot-core`)

- [x] **Phase 1: Cargo workspace skeleton**
  Create `rspot-core` (lib) and `rspot-cli` (bin with minimal `--help`/exit). Done when `cargo test` passes.
- [x] **Phase 2: `Span` byte-offset range**
  Add `Span { start: u32, end: u32 }` with `len`, `is_empty`, `slice(&str)`, and `merge`. Unit-test edge cases
  (empty, adjacent, invalid range assertion).
- [x] **Phase 3: `LineMap` byte-to-line/col index**
  Precompute line-start offsets and resolve byte offset -> 1-based `(line, col)` via binary search. Unit-test LF,
  CRLF, empty input, EOF, and multibyte UTF-8.
- [x] **Phase 4: `SourceId`, `SourceFile`, and `SourceTable`**
  Store loaded files behind `SourceId(u32)` with attached `LineMap` and `dir`/`name`/`ext` path helpers. Unit-test
  insertion, lookup, and path metadata.
- [x] **Phase 5: `Symbol` and `Interner`**
  Deduplicate strings behind `Symbol(u32)` with `intern(&str)` and `resolve(Symbol)`. Unit-test idempotency and
  distinctness.
- [x] **Phase 6: `Severity` and `Diagnostic` formatter**
  Add `Severity` (`Error`, `Warn`, `Info`), `Diagnostic`, and plain-text renderer
  `[Severity]: path@line:col - message` backed by `SourceTable` and `LineMap`. Unit-test all severities.

## Group B — Reusable Terminal & CLI Crates

Small, standalone crates with zero coupling to `rspot-core`, ready to reuse across CLI commands and other projects.

- [x] **Phase 7: `rspot-ansi` — colors, styles & terminal detection**
  Add `Style` (foreground/background colors, bold, dim, underline), `AnsiMode` (`Auto`, `Always`, `Never`),
  `NO_COLOR`/TTY detection, and styled string formatting that emits raw text when disabled. Unit-test enabled vs
  disabled output.
- [x] **Phase 8: `rspot-ansi` — ANSI-aware width & stripping**
  Add `strip_ansi(&str)` and `visible_width(&str)` so tables and wrapping align accurately even when cells contain
  color codes. Unit-test plain, styled, nested, and UTF-8 strings.
- [x] **Phase 9: `rspot-output` — vertically aligned `Table`**
  Add a `Table` builder with column headers, optional alignment (left/right), padding, ANSI-aware width calculation,
  and vertical column alignment across rows. Unit-test plain, styled, empty, and ragged rows.
- [x] **Phase 10: `rspot-output` — `Tree` & indented-block renderer**
  Add a lightweight `Tree` formatter using box-drawing connectors (`├──`, `└──`, `│`) for hierarchical output
  (later reused by `parse` and `inspect`). Unit-test single, nested, and empty trees.
- [x] **Phase 11: `rspot-cmd` — command spec & argument parser**
  Define `CommandSpec`, subcommands, positional args, and flags (`--bool`, `--opt <value>`, `-s` short forms, `--`
  terminator). Return structured `ParsedArgs` or clear errors on unknown flags, missing values, or extra args.
  Unit-test parsing and error cases.
- [x] **Phase 12: `rspot-cmd` — handler dispatch & auto-generated help**
  Add a `Command` trait/router so each command lives in its own module, plus formatted `--help` output built with
  `rspot-output` tables and `rspot-ansi` styling (including subcommand help). Unit-test dispatch and help rendering.

## Group C — Walking Skeleton (End-to-End Minimum)

Goal: 1 literal token (`"TODO"`), 1 rule (`forbid`), 1 CLI command working end-to-end on the reusable CLI stack.

- [x] **Phase 13: `TokenId`, `Token`, and `TokenStream`**
  Represent zero-copy tokens (`Token { id, span }`) and skipped unknown spans. Unit-test construction and iteration.
- [x] **Phase 14: Single-literal target lexer**
  Scan source bytes for 1 literal string into a `TokenStream`, collecting non-matching ranges as unknown spans.
  Unit-test 0, 1, multiple, and adjacent matches.
- [x] **Phase 15: Definition lexer**
  Lex `.rspot` identifiers, string literals, `{`, `}`, whitespace, and `//` comments with accurate `Span`s.
  Unit-test valid tokens and unexpected-character errors.
- [x] **Phase 16: Definition parser**
  Parse `source <name> from "<glob>" { warn|error|info <ID> forbid "<lit>" message "<text>" }`. Unit-test valid
  AST output and syntax diagnostics with exact `Span`.
- [x] **Phase 17: Lowering & `SourcePlan`**
  Lower the AST into a `SourcePlan` with 1 `TokenDef` (literal) and 1 `ForbidRule` using interned `Symbol`s.
  Unit-test lowered IDs and metadata.
- [x] **Phase 18: Single-token `forbid` evaluator**
  Match the lowered `ForbidRule` over a `TokenStream` and emit `Diagnostic`s with exact `(line, col)`. Unit-test
  zero hits, multiple hits, and line positions.
- [x] **Phase 19: CLI `rspot analyze` (wired via `rspot-cmd`)**
  Register `analyze <def.rspot> <dir>` as a `rspot-cmd` handler with `--no-color`, walk files by simple suffix
  matching (e.g. `.txt`), run the pipeline, render aligned findings via `rspot-output`/`rspot-ansi`, and exit `1`
  on errors / `0` otherwise. Add an end-to-end CLI integration test.

> **Milestone:** first working end-to-end binary catching a real pattern in a real folder on the full CLI stack.

## Group D — Built-in Test Runner

- [x] **Phase 20: Parse single-file `test` blocks**
  Parse `test "name" on <source> """ ... """ expect RULE at <line>` and `expect none`, handling triple-quoted
  dedenting. Unit-test parser output and line numbers.
- [x] **Phase 21: Execute `test` blocks**
  Run each test snippet in-memory via `SourceTable` and return structured pass/fail results with expected vs actual
  line diffs. Unit-test passing, missing, unexpected, and wrong-line cases.
- [x] **Phase 22: CLI `rspot test <def.rspot>`**
  Register `test` via `rspot-cmd`, render aligned/colored `[PASS]`/`[FAIL]` output using `rspot-output` and
  `rspot-ansi`, print summary counts and elapsed time, and exit `1` on failure. Add CLI integration test.

## Group E — Multi-Token Patterns & File Globs

- [x] **Phase 23: Multiple literals & longest-match lexer**
  Extend the target lexer to accept N literal tokens, always preferring the longest match at a position. Unit-test
  overlapping literals (e.g. `=` vs `==`, `:` vs `:=`).
- [x] **Phase 24: Alphanumeric word-boundary rule**
  Require alphanumeric literals to end on non-identifier boundaries so `"if"` never splits `iff` and `"type"`
  never splits `typedef`. Unit-test both symbol and keyword boundaries.
- [x] **Phase 25: Multi-token sequence patterns**
  Support `forbid "console" "." "log"` emitting a single `Diagnostic` spanning first-to-last token. Unit-test
  exact matches, partial matches, and intervening whitespace.
- [x] **Phase 26: Glob matcher**
  Implement normalized `/` glob matching supporting `**`, `*`, and `?`. Unit-test root, nested, extension, and
  double-star edge cases.
- [x] **Phase 27: `from` / `excluding` lists at `source` level**
  Parse multiple `from` and `excluding` globs and replace the Phase 19 suffix filter in `rspot analyze`.
  Add end-to-end directory filtering test.
- [x] **Phase 28: Per-rule `excluding` filter**
  Allow `excluding "<glob>"` on individual rules (e.g. skip `**/generated/**` only for one rule) without parsing
  files twice. Unit-test rule-level exclusion.

## Group F — Real-World Lexing, Skipping & Inspection

- [x] **Phase 29: `ignore comments`**
  Support `ignore comments "//", "#", "/*".."*/"` inside `source`, skipping comment ranges cleanly with no emitted
  tokens. Unit-test line comments, block comments, EOF without newline, and nested markers.
- [x] **Phase 30: `ignore strings` with escapes**
  Support `ignore strings "\"", "@\"".."\""` and backtick strings with `\"` / `""` escapes so patterns inside
  literals never fire. Unit-test escaped quotes and multiline verbatim strings.
- [x] **Phase 31: `ignore strings ... except` (interpolated strings)**
  Support `except "$\"".."{"` so expressions inside interpolated strings (e.g. `` `${expr}` `` or `$"...{expr}"`)
  are still analyzed. Unit-test plain vs interpolated strings.
- [x] **Phase 32: Built-in token classes**
  Add built-in `ident`, `int`, `str`, and `newline` usable inline inside patterns without declarations. Unit-test
  each class and longest-match interaction with keyword literals.
- [x] **Phase 33: Custom `token` char classes**
  Parse and lex custom `token` definitions supporting ranges (`'a'..'z'`), negation (`~'\n'`), `|`, `?`, `*`, `+`.
  Unit-test character ranges and negated classes.
- [x] **Phase 34: Explicit paired delimiters (`parens`, `braces`, `brackets`)**
  Match nested balanced `(...)`, `{...}`, and `[...]` safely while ignoring delimiters inside comments/strings.
  Unit-test nesting, empty groups, and unclosed-delimiter failure.
- [x] **Phase 35: Explicit flat `...` skip**
  Skip tokens flatly up to the next anchor token without inferring a delimiter from the preceding token. Unit-test
  trailing commas and mixed punctuation inside skipped spans.
- [x] **Phase 36: CLI `rspot tokenize`**
  Register via `rspot-cmd` and print a vertically aligned token + unknown-span table using `rspot-output` even
  when rules are incomplete. Add CLI integration test.
- [x] **Phase 37: CLI `rspot parse`**
  Register via `rspot-cmd` and print matched pattern trees (via `rspot-output` `Tree`) and skipped counts to make
  rule debugging transparent. Add CLI integration test.

## Group G — Captures, Expressions & Templates

- [x] **Phase 38: Alternation (`|`) & quantifiers (`?`, `*`, `+`)**
  Support `("A" | "B")`, optional items, and repetitions inside patterns with clean backtracking. Unit-test each
  combinator separately.
- [x] **Phase 39: Reusable `pattern` declarations**
  Parse and lower named `pattern` definitions (including recursive balanced patterns) into the single-pass parser.
  Unit-test reuse across two rules and cycle-safety.
- [x] **Phase 40: Named captures & partial-branch check**
  Support `name:ident` / `name:rule` captures and emit a compile-time error if a capture is not guaranteed on every
  alternation branch. Unit-test valid captures and rejected partial captures.
- [x] **Phase 41: Message & `why` interpolation**
  Support `{name}` in both `message` and `why`, with `{{`/`}}` escapes, keeping `[...]` as literal text. Unit-test
  interpolation, escapes, brackets, and unknown-placeholder errors.
- [x] **Phase 42: `where` comparison & boolean operators**
  Add `==`, `!=`, `<`, `<=`, `>`, `>=`, `!`, `&&`, `||` over captured strings/ints/bools. Unit-test precedence and
  short-circuit behavior.
- [x] **Phase 42a: Set membership (`in` / `not in`)**
  Add `value in ("a", "b")` and `value not in (...)` to `where` expressions. Unit-test strings, integers, helper
  results, negation, and the empty-list parse error.
- [x] **Phase 43: String helper methods**
  Add `.unquote()`, `.trim()`, `.lower()`, `.startsWith()`, and `.endsWith()` in `where` and interpolation.
  Unit-test each helper, including empty/quoted inputs.
- [x] **Phase 43a: Text helpers**
  Add `.includes(text)`, `.length()`, `.replace(from, to)`, and `.matches(pattern)` using the existing wildcard
  matcher. Unit-test substring, Unicode length, replacement, wildcard, and empty-search errors.
- [x] **Phase 44: Scoped `contains` / `does not contain`**
  Test whether a captured balanced group contains a sub-pattern (e.g. `args does not contain ("reason" "=" str)`).
  Unit-test present, absent, and nested occurrences.
- [x] **Phase 45a: Segment helpers**
  Add `.compact()`, `.first(sep)`, `.last(sep)`, `.parts(sep)`, and `.part(sep, index)` so dotted captures can be
  compared by structure.
  Unit-test whitespace, missing separators, and empty-separator errors.
- [x] **Phase 45: Nested `match` inside delimiters**
  Match inner patterns inside `parens`/`braces`/`brackets`, keeping the diagnostic span on the inner match (e.g.
  empty `reason = "   "`). Unit-test span accuracy and multiple inner hits.
- [x] **Phase 45b: `report <capture>`**
  Let a `forbid` rule point its diagnostic at one capture, so context tokens can be required without being
  reported. Unit-test span selection, default span, filtering, and the two compile-time errors.

## Group H — Facts & Cross-File / Cross-Language Joins

- [x] **Phase 46: `fact` declarations & implicit `file.*` metadata**
  Extract typed records carrying implicit `file.path`, `file.dir`, `file.name`, `file.ext`, `line`, and `span`.
  Unit-test extraction and metadata access.
- [x] **Phase 47: Computed fields on `fact`**
  Support derived fields inside a `fact` (e.g. `has_tag = chain contains ".tag("`). Unit-test boolean and string
  computed fields.
- [x] **Phase 48: `for each` rule syntax**
  Unify per-fact rules (`for each r in Route where !r.has_tag`). Unit-test filtering and `{r.field}` messages.
- [x] **Phase 49: CLI `rspot inspect`**
  Register via `rspot-cmd` and dump extracted facts, fields, computed values, and spans via `rspot-output` `Tree`.
  Add CLI integration test.
- [x] **Phase 50: Cross-file `unique Fact by (a, b)`**
  Detect duplicate composite keys across all files in a source and report each duplicate location. Unit-test same
  file, cross file, and distinct partial keys.
- [x] **Phase 51: Cross-file & cross-source joins**
  Support `require` and `forbid matching` across one or more `source` blocks; automatically schedule join evaluation
  after all referenced sources finish parsing. Unit-test missing companion files and cross-source matches.
- [x] **Phase 51a: Positional `within` joins**
  Add `require` / `forbid <Left> within <Right>`, matching left facts whose span lies inside a right fact in the same
  file. Unit-test containment, requirement, cross-file isolation, and self-exclusion.
- [x] **Phase 51b: `unless` exemptions on joins**
  Add `unless <expr>` and `unless matching <Source.Fact> on (keys)` clauses that skip left facts of `require` /
  `forbid` joins. Unit-test condition, matching, combined, and forbid exemptions.
- [x] **Phase 51c: Positional relations, `unless <relation>`, `end_line`, and `parent.*`**
  Add `before`, `after`, `same line as`, and `adjacent to` join relations, allow every positional relation inside
  `unless`, expose `end_line` on facts, and expose innermost `parent.*` fields for `forbid ... within`.
- [x] **Phase 51d: Derived joins, `left join`, fact chaining, and top-level `for each`**
  Add top-level `derive <Out> from <Left> [left] join <Right> [as <alias>] on (...)` with topological ordering,
  cycle detection, `where`, and computed fields so chains of 3+ facts feed joins, `group ... by (...)`, and
  top-level `for each <var> in <Source>.<Fact>` rules.
- [x] **Phase 52: Multi-file `test` blocks**
  Support `test "name" { file "a.ext" = """..."""; file "b.ext" = """..."""; expect ... }` for testing uniqueness
  and joins directly in `.rspot` files. Unit-test passing and failing cross-file tests.

## Group I — Real-World Validation Gate

Prove the engine and syntax against realistic multi-file repositories across distinct languages.

- [x] **Phase 53: Config suite (JSON)**
  Write a real-world JSON rule suite (missing companion file per directory + banned nested key) and test it on a
  multi-folder fixture repository.
- [x] **Phase 54: Policy suite (declarative DSL)**
  Write a rule suite covering package-scoped name collisions, unused imports, and filename conventions.
- [x] **Phase 55: Application code suite (general-purpose language)**
  Write a rule suite covering style checks, missing attribute reasons, required chained calls, and unique route
  registration across modules.
- [x] **Phase 56: Performance benchmark report**
  Measure end-to-end analyze timings on a repository with hundreds of files and record baseline numbers for future
  optimization phases.

## Group J — Developer Experience & Distribution

- [x] **Phase 57: Parallel per-file analysis (`std::thread::scope`)**
  Parallelize lex/parse/extract while sorting final diagnostics deterministically. Verify identical output order.
- [x] **Phase 58: Content-hash analysis cache**
  Cache per-file results keyed by definition hash + file hash, with `--no-cache` bypass. Verify cache hit/miss.
- [x] **Phase 59: Colored snippet diagnostics**
  Render source line context, underline carets, and `why` text using `rspot-ansi` (honoring `--no-color` and TTY).
- [x] **Phase 60: JSON & SARIF output formats**
  Add `--format text|json|sarif` for editor and CI integration. Snapshot-test both schemas.
- [x] **Phase 61: `import` across `.rspot` files**
  Allow composing rule suites across files with cycle detection and clear error spans.
- [x] **Phase 62: Bundled language presets**
  Ship optional language presets (e.g. `preset json`, `preset csharp`, `preset python`) implemented purely in
  `.rspot` definitions.
- [x] **Phase 63: `rspot-wasm` browser engine**
  Compile `rspot-core` to WebAssembly (with zero CLI/ANSI deps) exposing tokenize, parse, inspect, test, and
  analyze APIs.
- [x] **Phase 64: Zero-server browser playground**
  Build a static playground (Tokens, Parse Tree, Facts, Diagnostics, ZIP export/import) backed by `rspot-wasm`.
- [x] **Phase 65: Release pipeline**
  Produce static binaries (Linux, macOS, Windows) and a minimal container image on tagged releases.
  Cargo version changes on `main` create Git tags, publish Linux amd64 images to GitHub Container Registry,
  and publish Linux, macOS, and Windows archives with `SHA256SUMS` to GitHub Releases.
- [x] **Phase 65a: Offline HTML analysis dashboard**
  Add `--format html` with the documentation/playground appearance, searchable/grouped findings, local SARIF import,
  source snippets, duplicate merging, and saved dashboards. Verify CLI output, report models, and offline
  browser behavior.

---

## Expansion Backlog (For Future Agents)

Once Phase 56 is green (or as independent slices after Group H), future agents can extend this roadmap using the
same **one small reviewable PR per phase** rule.

### Reusable Component Opportunities
- Extract `rspot-glob` if glob matching is needed outside `rspot-core`.
- Extract `rspot-progress` (spinners / progress bars built on `rspot-ansi`) for large monorepo scans.
- Add `rspot-cmd` shell completion generation (`bash`, `zsh`, `fish`, `powershell`) from `CommandSpec`.
- Add `rspot-output` box/panel rendering and line-wrapping helpers for rich diagnostic snippets.

### Additional Query Operators
- Aggregations & scoping: `count(...)` and `group ... by (...)` implemented; `min`, `max`, `sum` remain backlog.
- Extra predicates: `in (...)`/`not in (...)`, cross-fact `exists`, and balanced-group `all`/`any`/`none`
  implemented; `matches <regex>` and collection `contains` remain backlog.
- Positional rules: `before`, `after`, `within`, `same line as`, `adjacent to` (implemented in Phases 51a and 51c).
- `let` bindings inside rules and `fact` blocks to keep complex predicates readable.

### Language Evolution
- Low-level escape hatch: explicit `tokens { ... }` / `grammar { ... }` blocks for exotic or indentation-sensitive
  formats (e.g. off-side rule via synthetic `INDENT`/`DEDENT` tokens).
- Optional `fix` / rewrite suggestions attached to diagnostics (dry-run preview first, apply mode later).
- Inline test expectations: `// ^ expect RULE` caret annotations as an alternative to `at <line>`.
- Rule tags, profiles, and CLI filters (`--select`, `--ignore`, `--severity`).
- Baseline / suppression files for gradual adoption on legacy repositories.

### Tooling, Quality & Performance
- Watch mode (`rspot watch`) for instant incremental feedback on save.
- LSP server backed by `rspot-core` (diagnostics, hover, go-to-definition for `.rspot` files).
- Optimizer warnings for dead rules/patterns while respecting `ignore` protection declarations.
- SIMD / Aho-Corasick pre-filtering for literal-anchored `forbid` rules in huge monorepos.
- Evaluate memory-mapped I/O vs `fs::read_to_string` and arena allocation for parse trees.
- Fuzzing (`cargo-fuzz`) on both `.rspot` parser and target skipping parser to guarantee zero panics.

### Guidelines for Contributing Agents
1. **Keep phases tiny:** aim for one cohesive concept per PR, reviewable in 2-5 minutes.
2. **Never add empty scaffolding:** each phase must wire up real, tested behavior.
3. **Keep concerns separated:** reusable terminal/CLI utilities belong in their own crates; `rspot-core` must stay
   free of terminal and CLI dependencies.
4. **Preserve transparent desugaring:** every sugar construct (`forbid`, inline literals, `contains`) must lower to
   inspectable IR so `tokenize`, `parse`, and `inspect` match what users wrote.
5. **Stay dependency-light:** hand-write lexers, parsers, CLI handlers, and output formatting unless an external
   crate is clearly required.
6. **Protect validation suites:** keep Phases 53-55 green after any lexer, parser, or evaluator change.
