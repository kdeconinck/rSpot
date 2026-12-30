# Your first policy

Write a focused check, prove it with two examples, and run it against a folder. You will build a rule that rejects
`FIXME` markers in text files.

## Create a tiny workspace

Create `rules.rspot` beside a `sample` folder containing `notes.txt`:

```text
my-policy/
├── rules.rspot
└── sample/
    └── notes.txt
```

Put this in `sample/notes.txt`:

```text
Release checklist
FIXME: decide how retries work.
```

File selection is relative to the directory passed to `analyze`. The rule definition can live elsewhere; its
location does not change the root of the source globs.

## Describe the policy

Put this in `rules.rspot`:

```rspot
source Notes from "**/*.txt" {
  error NO_FIXME
    forbid "FIXME"
    message "Resolve this FIXME before merging."
    why "Release work must have an explicit owner and resolution."
}

test "Reports an unresolved marker." on Notes """
  FIXME: decide how retries work.
""" expect NO_FIXME at 1

test "Allows resolved notes." on Notes """
  Retry policy is documented.
""" expect none
```

`source` names a group of inputs. `from` selects files. `error` chooses the severity and `NO_FIXME` gives the rule
a stable identifier. `forbid` describes the text pattern. `message` tells the reader what to change; `why` explains
the convention behind the change.

The literal `FIXME` has word boundaries: it does not match the middle of a longer word. No `ignore comments`
directive is present because a checklist marker in a comment is still relevant to this policy.

## Run the tests

From `my-policy/`, with the CLI on your `PATH`:

```sh
rspot test rules.rspot
```

Both tests pass. Triple-quoted snippets are dedented, so `at 1` refers to the first content line, not the line in
the `.rspot` file. `expect none` checks that the snippet produces no findings.

## Inspect and enforce

```sh
rspot tokenize rules.rspot sample/notes.txt
rspot parse rules.rspot sample/notes.txt
rspot analyze rules.rspot sample --show-snippets --no-cache
```

Tokens shows the recognized `FIXME` literal among unknown text. Parse shows the forbidden match and its span.
Analyze reports `NO_FIXME` on line 2. Because it is an error, the process exits `1`.

Replace `FIXME` with `Resolved` and run the analysis again. A clean scan exits `0`. Changing the severity to `warn`
keeps the finding visible but no longer makes that finding fail the command.

## Make the policy useful

::: tip Keep identifiers stable
Keep the rule ID stable so tests, `spot:ignore` suppressions, baselines, and report consumers can refer to it. Add a
clean case for every exception you intend to allow. When you are ready to go deep, continue to the
[debugger lab](debugger.md) or dive into the
[ShipGuard Master Tutorial](tutorial-01-foundation.md) covering 100% of rSpot.
:::
