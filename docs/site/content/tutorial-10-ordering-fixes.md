# Part 10: Iterative Swaps, `fix before` & `fix after`

In [Part 9](tutorial-09-ordering-detection.md), every ordering violation was detected cleanly with zero fixes. Now
you turn five of the six rules into **safe, convergent auto-fixes** — using:

- **Adjacent-pair swaps** converging via rSpot's bounded **10-pass `--fix` loop**.
- **`line_indent(first)`** so swapped lines keep the exact indentation of the line above.
- **`fix before nl "\n"`** to insert a blank line *before* a group boundary newline with zero trailing whitespace.
- **`fix after nl "\n"`** to insert a blank line *after* the final `using` directive's newline.

`MOVE_USINGS_INSIDE_NAMESPACE` stays **detection-only** in this chapter on purpose — seeing what remains after
`--fix` makes it crystal clear why [Part 11](tutorial-11-grouping-and-indent.md) needs `next_indent(...)` and
`.indent(...)`.

::: playground Compare against the Part 10 checkpoint
Open **[ShipGuard · Part 10 ↗](playground/?example=shipguard_part_10)** to inspect `policies/ordering.rspot`
with swap, `fix before`, and `fix after` enabled.
:::

## Step 1: Add the swap fix with `line_indent(first)`

For both `GROUP_SYSTEM_USINGS` and `SORT_USINGS`, we want to trade `first` and `second` while keeping the exact
newline(s) and indentation intact:

```rspot
    fix pair with "{second}{nl}{line_indent(first)}{first}"
```

Why every piece of that template matters:

- **`{second}`** — replaces the start of `pair`, which begins at `first`'s first non-whitespace token (so `first`'s
  existing leading spaces stay untouched in front of `{second}`).
- **`{nl}`** — preserves the exact line ending (`\n` or `\r\n`) and any blank line between the two statements.
- **`{line_indent(first)}`** — copies the leading horizontal whitespace (`' '` / `'\t'`) of `first`'s line so
  `{first}` lands at the exact same column as `{second}` did — whether the block is at column 0, 2 spaces, 4
  spaces, or tabs!
- **`{first}`** — moves the original first directive to the second line.

### How adjacent swaps converge without `sort()`

You do **not** need a built-in sorting function. Every pass of `rspot analyze --fix` fixes non-overlapping pairs,
writes the updated buffer, and re-runs until no fixable rule matches (up to **10 passes**):

- **Pass 1** swaps `Zeta.Tools` ↔ `OrderFlow.Core` and `System.Linq` ↔ `System.Collections.Generic` →
  `OrderFlow.Core`, `Zeta.Tools`, `System.Collections.Generic`, `System.Linq`.
- **Pass 2** bubbles `System.Collections.Generic` above `Zeta.Tools` →
  `OrderFlow.Core`, `System.Collections.Generic`, `Zeta.Tools`, `System.Linq`.
- **Later passes** keep bubbling `System.*` upward, re-sorting neighbors, and cleaning up group spacing until
  **zero** fixable findings remain — and if a rule set ever oscillates, rSpot detects the cycle and rolls the file
  back.

## Step 2: Add spacing fixes with `fix before`, `fix after`, and `gap`

Now add the three spacing fixes — and notice the **subtle whitespace trap** we avoid:

::: warning Why `fix before nl "\n"` instead of `fix before second "\n"`?
A captured `second:("using" ...)` starts *after* its leading indentation spaces. Inserting `\n` right before
`second` leaves those spaces behind as trailing whitespace on the blank line (`"    \n    using ..."`).
Anchoring on the **`nl:newline`** token inserts `\n` *before* the newline (at the end of the previous line),
producing a spotless blank line with zero trailing spaces!
:::

And why do we also need `COMPACT_SAME_USING_GROUP`?

Think about what happens mid-sort: `SEPARATE_USING_GROUPS` may insert a blank line between `System.Collections`
and `OrderFlow.Core` *while* `System.Linq` is still below `OrderFlow.Core`. When `GROUP_SYSTEM_USINGS` swaps
`System.Linq` above `OrderFlow.Core` carrying `nl:newline+`, that blank line ends up sitting between two
`System.*` directives. `COMPACT_SAME_USING_GROUP` (`fix gap with "\n"`) immediately collapses it back to a
single newline — and because its `where` clause is **disjoint** from `SEPARATE_USING_GROUPS`, the two rules
never fight each other!

## Step 3: Update `policies/ordering.rspot`

Replace `policies/ordering.rspot` with the five auto-fixes attached (keeping `MOVE_USINGS_INSIDE_NAMESPACE`
report-only for Part 11):

```rspot title="policies/ordering.rspot"
// policies/ordering.rspot — Part 10: Swaps, line_indent, fix before & fix after.

define is_system_ns(ns) = ns == "System" || ns.startsWith("System.")

pattern ns_name = ident ("." ident)*
pattern using_stmt = "using" ns_name ";"

source Ordering from ProductionCode excluding "**/Generated/**" {
  preset csharp

  warn MOVE_USINGS_INSIDE_NAMESPACE
    forbid
      region:(
        usings:(using_stmt (newline+ using_stmt)*)
        newline+
        header:("namespace" ns_name "{")
      )
    message "Move using directives inside the namespace declaration."
    tags "style"

  warn GROUP_SYSTEM_USINGS
    forbid
      pair:(
        first:("using" first_ns:ns_name ";")
        nl:newline+
        second:("using" second_ns:ns_name ";")
      )
    where !is_system_ns(first_ns.compact()) && is_system_ns(second_ns.compact())
    message "Move System using '{second_ns.compact()}' before '{first_ns.compact()}'."
    fix pair with "{second}{nl}{line_indent(first)}{first}"
    tags "style"

  warn SORT_USINGS
    forbid
      pair:(
        first:("using" first_ns:ns_name ";")
        nl:newline+
        second:("using" second_ns:ns_name ";")
      )
    where is_system_ns(first_ns.compact()) == is_system_ns(second_ns.compact())
      && first_ns.compact().lower() > second_ns.compact().lower()
    message "Sort '{second_ns.compact()}' before '{first_ns.compact()}'."
    fix pair with "{second}{nl}{line_indent(first)}{first}"
    tags "style"

  warn COMPACT_SAME_USING_GROUP
    forbid
      first:("using" first_ns:ns_name ";")
      gap:(newline newline+)
      second:("using" second_ns:ns_name ";")
    where is_system_ns(first_ns.compact()) == is_system_ns(second_ns.compact())
    report gap
    message "Remove blank line inside the same using group."
    fix gap with "\n"
    tags "style"

  warn SEPARATE_USING_GROUPS
    forbid
      first:("using" first_ns:ns_name ";")
      nl:newline
      second:("using" second_ns:ns_name ";")
    where is_system_ns(first_ns.compact()) && !is_system_ns(second_ns.compact())
    report second
    message "Insert a blank line before non-System using '{second_ns.compact()}'."
    fix before nl "\n"
    tags "style"

  warn BLANK_LINE_AFTER_USINGS
    forbid
      last_using:using_stmt
      nl:newline
      not followed by ("using" | newline | "}")
    report last_using
    message "Add a blank line after the using block."
    fix after nl "\n"
    tags "style"
}
```

## Step 4: Run `rspot analyze --fix` and inspect the result

With the CLI (after clicking **Export ZIP** in the Playground or in your local folder):

```sh
rspot analyze rules.rspot . --fix --no-cache
```

Output:

```text
[Warn] MOVE_USINGS_INSIDE_NAMESPACE (1)

  services/orders/OrderModule.cs@1:1 - Move using directives inside the namespace declaration.

Analyzed 2 file(s): 0 error(s), 1 warning(s), 0 info - Analysis took 0.002 seconds.
Fixed 11 issue(s) in 1 file(s).
```

And compare `services/orders/OrderModule.cs`:

::: compare before="Before (OrderModule.cs)" after="After Part 10 (--fix)"
```csharp
using Zeta.Tools;
using OrderFlow.Core;
using System.Linq;
using System.Collections.Generic;

namespace OrderFlow.Orders {
    public sealed class OrderModule {}
}
```
---
```csharp
using System.Collections.Generic;
using System.Linq;

using OrderFlow.Core;
using Zeta.Tools;

namespace OrderFlow.Orders {
    public sealed class OrderModule {}
}
```
:::

Notice how cleanly that worked:

- `System.*` directives are grouped first and sorted alphabetically.
- Non-`System` directives follow after a blank line (`fix before nl "\n"`), sorted alphabetically.
- No stray blank lines appear inside either group (`COMPACT_SAME_USING_GROUP`).
- Only **`MOVE_USINGS_INSIDE_NAMESPACE`** remains — and look at the indentation problem it poses:
  the `using` block is at **column 0**, while the body inside `namespace OrderFlow.Orders {` is indented by
  **4 spaces**!

`line_indent(usings)` would return `""` (column 0), which is *wrong* inside the namespace. That is the exact
problem `next_indent(...)` and `.indent(...)` solve in Part 11.

::: checkpoint Part 10 complete — ready for Part 11
You fixed **11 issues** across multiple passes using adjacent swaps, `line_indent(first)`, `fix before nl "\n"`,
`fix after nl "\n"`, and `COMPACT_SAME_USING_GROUP`. Next, you move the `using` block inside the namespace using
`next_indent(...)` and `.indent(...)` and verify every rule with **8 passing inline tests**.
:::
