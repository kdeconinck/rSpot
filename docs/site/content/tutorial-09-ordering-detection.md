# Part 9: Detecting Order & Group Violations

Single-line rules (`DateTime.Now` → `UtcNow`) are easy to picture because one match holds the whole answer.
**Ordering, grouping, and layout rules** are harder: they span multiple lines, compare neighbors, care about
blank lines, and move code across indentation boundaries.

Instead of jumping straight to one big auto-fix, Parts 9–11 break the problem into three calm steps:

1. **Part 9 (this chapter):** Detect every placement, grouping, sorting, and spacing problem — **no fixes yet**.
2. **[Part 10](tutorial-10-ordering-fixes.md):** Add multi-pass swap fixes, `line_indent(...)`, `fix before`, and
   `fix after`.
3. **[Part 11](tutorial-11-grouping-and-indent.md):** Add `next_indent(...)` and `.indent(...)`, then lock down
   every rule with **8 multi-pass inline tests**.

::: playground Compare against the Part 9 checkpoint
Open **[ShipGuard · Part 9 ↗](playground/?example=shipguard_part_9)** to inspect the detection-only
`policies/ordering.rspot` rules on `services/orders/OrderModule.cs`.
:::

## Step 1: Inspect the messy target file

Look at `services/orders/OrderModule.cs` in *OrderFlow*:

```csharp title="services/orders/OrderModule.cs"
using Zeta.Tools;
using OrderFlow.Core;
using System.Linq;
using System.Collections.Generic;

namespace OrderFlow.Orders {
    public sealed class OrderModule {}
}
```

Four separate conventions are broken here at once:

1. **Placement:** The `using` block sits *above* `namespace OrderFlow.Orders {` instead of inside it.
2. **Grouping:** `System.*` namespaces must appear *before* non-`System` namespaces.
3. **Sorting:** Inside each group, namespaces must be sorted alphabetically (case-insensitively).
4. **Spacing:** Distinct groups need a blank line between them, the same group must not have stray blank lines,
   and the final `using` needs a blank line before the class declaration.

::: tip Why decompose one layout policy into six tiny rules?
Trying to match an arbitrary-length `using` list and sort it inside a single pattern does not scale — rSpot has
no `sort()` template function. Splitting the policy into small **local invariants** lets every rule stay readable,
testable, and easy to inspect in `rspot parse`.
:::

## Step 2: Create `policies/ordering.rspot` (helpers + patterns)

Start with one `define` helper and two tiny patterns so every rule shares the same definition of a `System.*`
namespace and a `using` directive:

```rspot title="policies/ordering.rspot (header)"
// policies/ordering.rspot — Part 9: Detecting using order, grouping & spacing.

define is_system_ns(ns) = ns == "System" || ns.startsWith("System.")

pattern ns_name = ident ("." ident)*
pattern using_stmt = "using" ns_name ";"
```

- **`is_system_ns(ns)`** matches both `System` itself and dotted sub-namespaces like `System.Linq`. We check
  `"System."` (with the trailing dot) so a hypothetical `SystemMetrics` namespace is **not** misclassified as
  `System`.
- **`ns_name`** matches dotted identifiers regardless of whitespace around dots — we call `.compact()` before
  comparing strings so `System . Linq` and `System.Linq` behave identically.
- **`using_stmt`** reuses `ns_name` for any `using Foo.Bar;`.

## Step 3: Add the six detection-only rules

Create `policies/ordering.rspot` with all six rules — still **without** any `fix` clauses so you can verify every
match location and message first:

```rspot title="policies/ordering.rspot"
// policies/ordering.rspot — Part 9: Detecting using order, grouping & spacing.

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
    tags "style"

  warn COMPACT_SAME_USING_GROUP
    forbid
      first:("using" first_ns:ns_name ";")
      gap:(newline newline+)
      second:("using" second_ns:ns_name ";")
    where is_system_ns(first_ns.compact()) == is_system_ns(second_ns.compact())
    report gap
    message "Remove blank line inside the same using group."
    tags "style"

  warn SEPARATE_USING_GROUPS
    forbid
      first:("using" first_ns:ns_name ";")
      nl:newline
      second:("using" second_ns:ns_name ";")
    where is_system_ns(first_ns.compact()) && !is_system_ns(second_ns.compact())
    report second
    message "Insert a blank line before non-System using '{second_ns.compact()}'."
    tags "style"

  warn BLANK_LINE_AFTER_USINGS
    forbid
      last_using:using_stmt
      nl:newline
      not followed by ("using" | newline | "}")
    report last_using
    message "Add a blank line after the using block."
    tags "style"
}
```

**Why each rule is shaped the way it is:**

- **`MOVE_USINGS_INSIDE_NAMESPACE`** uses **`newline+`** (not just `newline`) inside `usings` so it still catches
  the *entire* block even when a blank line already separates `System.*` from non-`System`.
- **`GROUP_SYSTEM_USINGS`** and **`SORT_USINGS`** compare *adjacent* pairs separated by `nl:newline+`. Notice we
  also capture `nl` and `pair` up front — Part 10 will reuse those exact captures for the swap fix!
- **`COMPACT_SAME_USING_GROUP`** matches `gap:(newline newline+)` — two or more newlines means at least one blank
  line sits between two `using`s in the *same* group.
- **`SEPARATE_USING_GROUPS`** matches the *opposite* case: a single `nl:newline` between a `System.*` line and a
  non-`System` line. Because its condition is disjoint from `COMPACT_SAME_USING_GROUP`, the two rules can never
  disagree.
- **`BLANK_LINE_AFTER_USINGS`** uses a negative lookahead (`not followed by ("using" | newline | "}")`) so it
  fires only when the final `using` line touches a declaration directly.

::: note Overlapping pairs are intentional
`SORT_USINGS` compares `(line 1, line 2)` and `(line 3, line 4)` independently; `GROUP_SYSTEM_USINGS` compares
`(line 2, line 3)`. rSpot's pattern engine reports each violating pair, and in Part 10 you will see how the
10-pass `--fix` loop turns local pair checks into a globally sorted file.
:::

## Step 4: Wire `rules.rspot` and verify all findings

```rspot title="rules.rspot"
// ShipGuard · Part 9: Detecting order & group violations
import "policies/shared.rspot"
import "policies/ordering.rspot"
```

Run analysis (or open the **Findings** tab in the Playground):

```sh
rspot analyze rules.rspot . --no-cache
```

You should see **4 warnings** across **2 analyzed `.cs` files** (`OrdersController.cs` has no violations; all 4
findings are in `services/orders/OrderModule.cs`):

| Rule | Location | Message |
| --- | --- | --- |
| `MOVE_USINGS_INSIDE_NAMESPACE` | `OrderModule.cs@1:1` | Move using directives inside the namespace declaration. |
| `SORT_USINGS` | `OrderModule.cs@1:1` | Sort 'OrderFlow.Core' before 'Zeta.Tools'. |
| `GROUP_SYSTEM_USINGS` | `OrderModule.cs@2:1` | Move System using 'System.Linq' before 'OrderFlow.Core'. |
| `SORT_USINGS` | `OrderModule.cs@3:1` | Sort 'System.Collections.Generic' before 'System.Linq'. |

The three spacing rules (`COMPACT_SAME_USING_GROUP`, `SEPARATE_USING_GROUPS`, and `BLANK_LINE_AFTER_USINGS`) are
silent *for now* because there is no `System` → non-`System` boundary yet and there is already a blank line
before `namespace`. They will wake up automatically in Part 10 as the swaps run!

## Step 5: Inspect the `Parse tree` before writing fixes

Always verify captures *before* attaching auto-fixes:

1. In the Playground, set **Target** to `services/orders/OrderModule.cs` and open **Parse tree**.
2. Locally, run:

```sh
rspot parse rules.rspot services/orders/OrderModule.cs
```

Confirm that:

- `region`, `usings`, and `header` cover lines 1–6 cleanly.
- `first`, `first_ns`, `nl`, `second`, and `second_ns` capture the exact token spans on each violating pair.
- `nl` is **only** the newline token (`\n` or `\r\n`), **not** the leading spaces on the next line — Part 10
  relies on that detail to avoid trailing whitespace.

::: checkpoint Part 9 complete — ready for Part 10
You built all six detection rules in `policies/ordering.rspot` and verified **4 warnings** on `OrderModule.cs`
plus exact capture spans in `Parse tree`. Next, you add iterative swap fixes with `line_indent(...)`, plus
`fix before` and `fix after` for group and block spacing.
:::
