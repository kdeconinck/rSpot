# The debugger lab

Build a policy for a small route language by observing one stage at a time. Every step has a runnable definition,
a concrete question, and a checkpoint you can verify before moving on.

::: playground Open any stage of the Debugger Lab live
Start from scratch with **[Starting point ↗](playground/?example=debugger_start)**, or jump straight to
**[Step 1: Lexing ↗](playground/?example=debugger_step_1)**,
**[Step 2: Parse tree ↗](playground/?example=debugger_step_2)**,
**[Step 3: Facts ↗](playground/?example=debugger_step_3)**, or
**[Step 4: Rules & tests ↗](playground/?example=debugger_step_4)**.
:::

## What you will build

Our language declares routes with a verb, a quoted path, and a body. The policy must report public routes and reject
duplicate verb/path pairs across files. It should ignore comments and keep nested bodies separate.

[Download the input](downloads/debugger/routes.conf), or save this as `routes.conf`:

{{example:debugger/routes.conf}}

Save the input and the definitions below in one folder, `route-lab/`. Run the commands from that folder. Definition
filenames differ by stage so you can compare them without losing your work. The final entry point is `rules.rspot`.

For the browser workflow, open the [playground](playground/), replace `rules.rspot` with the current stage, and add
`routes.conf` as an input file. Keep **Auto-run** enabled. All the named views below are in the results pane.

## 1. Observe the lexical surface

Start with [01-lex.rspot](downloads/debugger/01-lex.rspot):

{{example:debugger/01-lex.rspot}}

```sh
rspot tokenize --no-color 01-lex.rspot routes.conf
```

In the playground, select `routes.conf` as the target and open **Tokens**.

Look for the `route` literal, `GET` as an identifier, quoted paths as `str`, and each balanced body as `braces`.
Comments should not become tokens. Capturing `str` keeps ordinary quoted values visible to this pattern even with
`ignore strings` configured.

A token definition is registered when a rule or fact references it. An empty source with only ignore directives
will not magically recognize every identifier and delimiter in your language. The `Route` declaration gives this
stage something specific to recognize.

**Checkpoint:** both route headers and their bodies are visible. Whitespace can still appear in the unknown spans.
You are not trying to reach zero unknown bytes. Whitespace and irrelevant text need no complete grammar, but unknown
non-whitespace text between required adjacent tokens can prevent a match. Inspect the first unexpected span.

::: warning Never add a catch-all custom token
Do not add a catch-all custom token to make the unknown list disappear. It can overlap useful tokens and hide
the exact boundary you need to understand.
:::

## 2. Make a forbidden pattern visible

Use [02-parse.rspot](downloads/debugger/02-parse.rspot):

{{example:debugger/02-parse.rspot}}

```sh
rspot parse --no-color 02-parse.rspot routes.conf
```

In the playground, open **Parse tree**, keeping the same input target. Expand the match to see its captures, token
steps, spans, and previews. Click a source location to select its text in the editor.

There is one `PUBLIC_ROUTE` match, starting at line 2. `where` filters out the private health route. The body
capture includes the balanced `{ ... }` group, and `contains` searches inside that capture for the relevant token
sequence. The condition tolerates spaces around `=`.

**Checkpoint:** the public route matches, and the health route does not. Change `true` to `false` in the orders
body: the match disappears. Put `public = true` in a `#` comment: it still must not match.

![The route policy and its single forbidden match in the playground.](../assets/debugger-parse.png)

### Why balanced groups matter

A flat pattern such as `"route" ... "public" "=" "true"` does not know where one route ends. It can skip into a later
route and attribute the result to the wrong start. `braces` establishes a structural boundary first; `contains`
then stays inside that boundary. The same principle applies to `parens` for calls and `brackets` for bracketed data.

`parse` displays matching `forbid` and `fact` patterns (including captures and `where` pass/fail outcomes). To see
evaluated field values, computed booleans, and cross-file traces, inspect records with `inspect` instead.

## 3. Turn the structure into reusable records

Move to [03-facts.rspot](downloads/debugger/03-facts.rspot):

{{example:debugger/03-facts.rspot}}

```sh
rspot inspect --no-color 03-facts.rspot routes.conf
```

In the playground, open **Facts**. Select each `Route` card to inspect its fields and metadata.

You should find two facts:

| Record | `verb` | `path` text | `is_public` |
| --- | --- | --- | --- |
| Orders | `GET` | `"/orders"` | `true` |
| Health | `GET` | `"/health"` | `false` |

`verb`, `path`, and `body` are captured text. `is_public` is a computed boolean. The quoted path remains quoted in
the stored capture; `.unquote()` is a transformation you apply when a rule or message needs its contents.
Each fact also has `file.path`, `file.dir`, `file.name`, `file.ext`, `line`, `start`, `end`, and `span` metadata
(plus `end_line` in top-level joins, `group`, `derive`, top-level `for each`, and deferred cross-fact computed fields).

**Checkpoint:** inspect the boolean value, not just the presence of the record. Change one body's flag and confirm
that only the corresponding fact changes. If a record is missing, simplify the matching pattern before writing a
rule that depends on that record.

![Two Route records with captured fields and a computed boolean.](../assets/debugger-inspect.png)

## 4. Enforce local and repository contracts

Save the final [rules.rspot](downloads/debugger/rules.rspot):

{{example:debugger/rules.rspot}}

The `for each` rule filters extracted records by the computed boolean. The `unique` rule compares the raw captured
verb and path across every matching file in `Routes`. It keeps the first record in deterministic path/offset order
and reports later duplicates.

The duplicate test uses private routes deliberately. That isolates duplicate detection from the public-route rule,
so a failure has one useful explanation.

```sh
rspot test --no-color rules.rspot
rspot analyze --no-color rules.rspot . --show-snippets --no-cache
```

All four inline tests pass. Analysis of the supplied `routes.conf` reports one warning on line 2. It exits `0`
because there are no error findings. Create `copy.conf` containing a private `GET "/orders"` route and rerun: the
scan now reports `DUPLICATE_ROUTE` and exits `1`.

Inline tests do not become repository inputs: the source glob selects `.conf` files, not the `.rspot` definitions.

## 5. Read a failure in the right stage

| Symptom | First inspection | What to check |
| --- | --- | --- |
| Neither route is recognized | Tokens | Input path matches the glob; literals and captures are referenced. |
| A route never finishes matching | Tokens, then Parse tree | Sequence, unknown gaps, and balanced delimiters. |
| The wrong route is public | Parse tree | The scope of the `body` capture and the `contains` expression. |
| A rule sees no records | Facts | Fact pattern, selected source, and input target. |
| A duplicate is missed | Multi-file test | Both files are supplied; compare their exact key values. |
| A clean example reports something else | Tests | Other active rules and the single expectation in the test. |

A syntax or lowering error points to the definition. A finding points to input text. Keep that distinction when
clicking spans in the playground or reading CLI locations.

## Adapt the lab to your own language

Collect three real inputs: a violation, an allowed example, and a near miss. Choose one structural landmark such as
a declaration keyword or call name. Recognize it with built-ins and literals, add balanced boundaries, inspect the
captures, and only then write the policy condition.

For simple exclusions, a `forbid` pattern is enough. Extract facts when several rules reuse the same structure or
when records must be compared across files. Continue with the [custom DSL walkthrough](custom-dsl.md) to build
naming, uniqueness, and dependency checks together.
