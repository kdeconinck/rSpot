# Design checks for a custom DSL

A language does not need a compiler plugin to have repository policies. Extract the records that express your
conventions, inspect them, and compare them with simple joins.

::: playground Try this custom DSL suite live in the Playground
Open **[Custom DSL checks ↗](playground/?example=scenario_custom_dsl)** with `access_policy.policy`, uniqueness,
unused imports, filename rules, and all 9 inline tests preloaded!
:::

## Define the contract before the grammar

Our policy DSL has packages, imports with aliases, and named rules. We want three checks:

1. Rule names are unique within each package directory.
2. Imports are actually referenced in the same file.
3. Filenames are lowercase and end in `_policy.policy`.

The unit of uniqueness is the directory, not a fully resolved package declaration. That is a deliberate convention.
If your actual package identity differs from the folder structure, this key will not enforce that identity.

Use [access_policy.policy](downloads/dsl/access_policy.policy) as the first input:

{{example:dsl/access_policy.policy}}

There are two imports but only `roles` is referenced. We will report `audit` at its declaration rather than at an
unrelated usage site.

## Extract only the records you need

Start with this definition:

```rspot
source Policy from "**/*.policy" {
  ignore comments "//"
  ignore strings "\""

  fact Package match "package" name:ident
  fact Import match "import" path:str "as" alias:ident
  fact Usage match alias:ident "." member:ident
  fact Rule match "rule" name:ident "{"
}
```

```sh
rspot tokenize rules.rspot access_policy.policy
rspot inspect rules.rspot access_policy.policy
```

**Checkpoint:** inspect one `Package`, two `Import` records, one `Usage`, and one `Rule`. Confirm that import aliases
are stored as `roles` and `audit`, and the usage alias is `roles`. A mention in a comment or ordinary string should
not create a `Usage` record. Capturing the import path as `str` keeps that quoted value available.

We do not parse `permit` expressions fully. The check needs only the `alias.member` surface. This means an
unrelated dotted expression with the same alias spelling also counts as usage. If that distinction matters in your
DSL, narrow `Usage` to the syntactic context you actually support and add a near-miss test.

## Enforce package-local uniqueness

Add this rule inside `source Policy`:

```rspot
error DUPLICATE_RULE
  unique Rule by (file.dir, name)
  message "Duplicate rule '{name}' in package '{file.dir}'."
  why "Rule names must be unique within each package directory."
```

`file.dir` is implicit metadata; `name` comes from the capture. A duplicate in the same directory is a violation,
including a duplicate in a different file. The same spelling in another directory is allowed. Deterministic
path/offset ordering means later occurrences are reported consistently.

Use a multi-file inline test to prove the cross-file behavior. Keep the two records on the same line number if the
only thing the test is meant to distinguish is their directory.

## Join declarations to usages

Place this rule outside the source block:

```rspot
warn UNUSED_IMPORT
  require Policy.Import matching Policy.Usage on (file.path, alias)
  message "Import alias '{alias}' in '{file.path}' is never used."
  why "Remove unused imports to keep policy dependencies minimal."
```

`require` means every left-hand `Import` must have a right-hand `Usage` with the same key. Including `file.path`
prevents a usage in another file from satisfying this import accidentally. The two sides use the same key field
names and values. This is a match on extracted data, not semantic name resolution.

Run `analyze` against the folder: the sample's `audit` import should produce one warning. Comments containing
`audit.Record` and strings containing that text must not make it disappear.

## Check metadata as well as syntax

Inside the source, add:

```rspot
warn INVALID_POLICY_FILENAME
  for each p in Package
  where p.file.name != p.file.name.lower() || !p.file.name.endsWith("_policy.policy")
  message "Policy file '{p.file.name}' must be lowercase and end with '_policy.policy'."
```

This produces one filename finding per extracted package declaration. Files with no package declaration produce no
`Package` fact and therefore no filename finding. If your language allows missing packages, decide whether that
needs a separate convention rather than assuming this check covers it.

## Run the complete suite

Download [the complete policy and its nine tests](downloads/dsl/rules.rspot). It contains positive and negative
examples for all three contracts, including comments, strings, duplicate names across directories, and filename
variations.

```sh
rspot test rules.rspot
rspot inspect rules.rspot access_policy.policy
rspot analyze rules.rspot . --show-snippets --no-cache
```

All nine tests pass. The supplied input produces one `UNUSED_IMPORT` warning. For a larger fixture repository, see
[the policy suite](https://github.com/kdeconinck/rSpot/tree/main/examples/policy-suite).

## Evolve the language safely

Treat a new syntax form as a new fixture. First make its records visible in **Facts**. Then add the rule and a
counterexample that must stay clean. Split definitions into [imported suites](rule-suites.md) once independent
language areas have their own tests. Keep source names unique across the full suite.

You now have a policy model for an internal DSL: a lexical surface, inspectable records, explicit join keys, and
executable examples documenting the intended boundary of each convention.
