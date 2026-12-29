# Test your policies

Store examples beside the rules so changes to matching behavior are reviewable. A small negative case is as valuable
as a violation: it protects you from a rule that starts matching too much.

## Single-source tests

Use a named source to test a local pattern without creating a real input file:

```rspot
source Notes from "**/*.txt" {
  warn NO_TODO forbid "TODO" message "Resolve this TODO."
}

test "Reports the marker." on Notes """
  TODO: assign an owner.
""" expect NO_TODO at 1

test "Allows completed work." on Notes """
  Owner assigned.
""" expect none
```

The snippet is dedented. Expected line numbers are one-based relative to that dedented content. A single-source
test selects the source explicitly; use multi-file tests for behavior that depends on a chosen input path.

Run `rspot test rules.rspot` or open **Tests** in the playground. A failed expectation makes the CLI exit `1`.
Warnings in an expected result do not make a test fail simply because they are warnings; the test checks its
expectation.

## Multi-file tests

Use virtual paths and text to test uniqueness, joins, exclusions, and filename conventions:

```rspot
source Api from "**/*.api" {
  fact Route match verb:ident path:str
  error DUPLICATE_ROUTE
    unique Route by (verb, path)
    message "Duplicate {verb} {path}."
}

test "Reports the same route in another module." {
  file "a.api" = """
    GET "/orders"
  """;
  file "b.api" = """
    GET "/orders"
  """;
  expect DUPLICATE_ROUTE at 1
}
```

Virtual file paths pass through source globs. Use the same directory and filename shapes your production inputs
use. For a join, include an allowed pair and a missing pair in separate tests so failures remain easy to interpret.

## Build a useful matrix

For each rule, cover the cases that define its boundary:

| Case | What it protects |
| --- | --- |
| Smallest violation | The basic matching sequence and expected rule ID. |
| Smallest allowed case | The intended exception or clean input. |
| A mention in a comment or string | Your lexical ignore conventions. |
| Nested or adjacent constructs | Scope boundaries and accidental wildcard spillover. |
| Different paths or directories | Glob selection, metadata keys, and exclusions. |
| Two files with related records | Cross-file joins and uniqueness. |

Use one `expect` per test block. Prefer separate tests over a large mixed snippet that could fail for unrelated
reasons. `expect none` checks that all active rules stay quiet on that snippet, making it a useful regression check.
For repository-level `require any` rules (which have no file or line), write `expect RULE` without `at <line>`.

To verify a rule's `fix` output and confirm cycle-free convergence, append `fix """..."""` (or a single-line string):

```rspot
test "Adds blank line before rule." on api """
  rule A {}
  rule B {}
""" expect BLANK_LINE_BEFORE_RULE at 2 fix """
  rule A {}

  rule B {}
"""
```

`fix` cannot be combined with `expect none`.

## Diagnose a failed test

Read the named test and the unexpected diagnostic first. Reproduce the snippet as an input file and run the
appropriate debugger stage: Tokens for recognition, Parse tree for `forbid` and `fact` pattern matches (including
captures and `where` outcomes), and Facts for evaluated fields, derived facts, and cross-file traces.
If a computed field or predicate fails to evaluate, the test fails; evaluation errors are not silently treated as
clean inputs.

Imported tests run with the entry suite. Keep test names descriptive enough to identify their language area in a
larger suite. Follow [rule suites](rule-suites.md) to organize related checks without duplicating declarations.
