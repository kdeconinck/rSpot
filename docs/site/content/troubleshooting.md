# Troubleshooting

Find the earliest stage where reality differs from your expectation. A missing fact is usually easier to explain
than a missing repository-wide finding.

## No findings at all

Check the selected input paths against `from` and `excluding`. Globs are relative to the analysis root, not the
rule file. In the playground, virtual paths matter just as much as the contents. A file named `sample.txt` will
not enter a source selecting `**/*.cs`.

Then distinguish a clean result from an engine error. CLI failures go to stderr with exit `1`; the browser API has
`ok: false`; playground views show errors and an `!` counter. An empty array from a successful operation is a
different result from a failed operation.

## Tokens are missing or unexpected

Run `tokenize` on the smallest failing input. Only relevant token classes and patterns are registered; an empty
source does not expose a complete language lexer. A rule referencing `ident` makes identifiers relevant to that
pattern. Capturing `str` keeps ordinary quoted values available even with string skipping configured.

Check ignore markers, word boundaries, and longest-match operator priority. `"=="` wins over `"="` when both are
relevant. A literal `"if"` does not match inside `iffy`. Whitespace in unknown spans is normal; unknown non-whitespace
text between adjacent required tokens can stop a match. Ignored comments may appear between adjacent tokens,
but ignored strings are not equivalent to whitespace there.

Overlapping custom tokens fail at compile time. Narrow their starting characters instead of adding catch-all
patterns. Balanced groups and ordinary delimiter literals can coexist; exact literals also satisfy compatible
built-in classes such as `ident`.

## A match crosses into the next declaration

Flat `...` skips tokens until its next anchor, without balancing delimiters. It may cross a closing parenthesis or
a neighboring declaration. Capture `parens`, `braces`, or `brackets` first and inspect inside that scope, or describe
the supported repeating sequence explicitly. The [debugger lab](debugger.md#why-balanced-groups-matter) demonstrates
the distinction with adjacent routes.

## Parse tree is empty but analysis works

`parse` reports `forbid` matches. Fact-based policies use `inspect`. A `for each` or `unique` rule can report findings
without a parse tree entry. In the playground, choose the correct target file for the file-specific debugger views;
Findings covers all files.

## A join or duplicate check is wrong

Inspect both record types. Compare the exact field values, including quotes, case, and file metadata. Captured
strings retain quotes until transformed. Include `file.path` or `file.dir` in the key when your convention has a
file-local or directory-local scope. Omitting that key intentionally broadens the match scope.

For `require`, ask which left-hand record lacks a matching right-hand key. For `forbid matching`, ask which left-hand
record has a matching right-hand key. Both run after extraction across the supplied files. A multi-file test makes
the repository shape explicit without relying on a real folder layout.

## An evaluation error appears

Read the named subject and location. Invalid predicates, failed computed fields, or unavailable key fields are
explicit errors, not clean results. Confirm field names, types, and captures in `inspect`. A capture used in only
some alternation branches cannot be referenced safely and is rejected during compilation.

## An import cannot be found

Paths resolve relative to the importing definition. Keep source names unique across a suite, and check for cycles.
In the browser, only virtual definitions reachable from the explicit entry participate. Renaming a file in the
playground does not rewrite import strings; update those references yourself. ZIP import preserves nested paths,
whereas ordinary file pickers supply filenames without their parent directories.

## A test reports the wrong line

Triple-quoted snippets are dedented before testing. Expected line numbers start at the first content line. Keep one
expectation per block and use a multi-file fixture for filename or directory-dependent behavior. A giant mixed
fixture can hide which rule actually changed; reduce it until one observation explains the failure.

## Browser edits disappeared

The playground keeps work in memory. Export a ZIP before refreshing or closing. After extracting it, run the CLI
against its `files/` directory. Definition files live beside that directory and preserve their relative import paths.

If a browser feature such as workers, clipboard access, or deflated ZIP import is unavailable, use the direct engine
fallback, select code to copy, or export stored ZIPs.
See [the playground guide](playground-guide.md) for supported limits.

## Understand current boundaries

rSpot does not currently implement type inference, semantic symbol resolution, transitive dependency closure,
lexical scope (`parent.*` is supported only on `forbid ... within`), baselines, inline suppression directives, or
CLI rule/severity filters.
Do not design a policy around those features. Model the text structure you can inspect and use
explicit facts and join keys for the relationships available today.
