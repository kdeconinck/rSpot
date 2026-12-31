# Part 11: `next_indent`, `.indent()` & Multi-Pass Tests

In [Part 10](tutorial-10-ordering-fixes.md), `OrderModule.cs` ended up grouped, sorted, and cleanly spaced — but
still sitting at column 0 *above* `namespace OrderFlow.Orders {`. In this final chapter you finish
`MOVE_USINGS_INSIDE_NAMESPACE` using **`next_indent(...)`** and **`.indent(...)`**, verify the full `--fix`
pipeline ends at **0 warnings**, and lock down every rule with **8 inline tests**.

::: playground Open the complete ordering suite
Load **[ShipGuard · Part 11 ↗](playground/?example=shipguard_part_11)** to run all 6 ordering rules and all 8
passing inline tests live on *OrderFlow*!
:::

## Step 1: Compare the three indentation helpers

rSpot gives templates three explicit indentation helpers — no hidden auto-formatting:

| Helper | What it returns / does | When to use it |
| --- | --- | --- |
| `line_indent(cap)` | Spaces/tabs of the line holding `cap.start` | Match the **current** line (pair swaps) |
| `next_indent(cap[, "fb"])` | Spaces/tabs of first non-empty line below `cap.end` | Match the **target block** body |
| `.indent(prefix)` | Prepends `prefix` to each non-empty line | Indent a multi-line capture cleanly |

In `MOVE_USINGS_INSIDE_NAMESPACE`, `header` is `namespace OrderFlow.Orders {`:

- The first non-empty line below `header.end` is `    public sealed class OrderModule {}` →
  `next_indent(header, "    ")` returns **`"    "`** (4 spaces).
- In a 2-space file (`  public sealed class Compact {}`), the exact same rule returns **`"  "`** (2 spaces)!
- If the namespace ends at EOF with no body line below `{`, it falls back to **`"    "`**.
- Calling `usings.indent(next_indent(header, "    "))` prepends that exact indent to every `using` line while
  leaving any blank line between groups empty (no trailing whitespace).

::: tip Why NOT add a trailing `\n` inside `MOVE_USINGS_INSIDE_NAMESPACE`?
Look at the fix template below — there is deliberately **no** extra `\n` at the end:

```rspot
    fix region with "{header}\n{usings.indent(next_indent(header, \"    \"))}"
```

If a class declaration follows directly below, **`BLANK_LINE_AFTER_USINGS`** (`fix after nl "\n"`) automatically
adds the single blank line on the next pass. If the namespace has no following line (EOF), nothing adds a stray
trailing blank line! Each rule owns exactly one job.
:::

## Step 2: Finish `policies/ordering.rspot`

Add the `fix region with ...` clause to `MOVE_USINGS_INSIDE_NAMESPACE`:

```rspot title="policies/ordering.rspot"
// policies/ordering.rspot — Part 11: next_indent, .indent & complete ordering.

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
    fix region with "{header}\n{usings.indent(next_indent(header, \"    \"))}"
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

## Step 3: Write `policies/ordering-tests.rspot`

Create `policies/ordering-tests.rspot` to guard every single rule, the `next_indent` fallback, multi-pass
convergence, and a clean already-formatted file:

```rspot title="policies/ordering-tests.rspot"
// policies/ordering-tests.rspot — Part 11: Multi-pass ordering & indent tests.
import "ordering.rspot"

test "Moves file-level usings inside namespace matching body indent." on Ordering """
  using OrderFlow.Core;

  namespace OrderFlow.Orders {
      public sealed class Demo {}
  }
""" expect MOVE_USINGS_INSIDE_NAMESPACE at 1 fix """
  namespace OrderFlow.Orders {
      using OrderFlow.Core;

      public sealed class Demo {}
  }
"""

test "Falls back to 4 spaces when namespace has no following line." on Ordering """
  using System.Linq;

  namespace OrderFlow.Orders {
""" expect MOVE_USINGS_INSIDE_NAMESPACE at 1 fix """
  namespace OrderFlow.Orders {
      using System.Linq;
"""

test "Swaps System using above non-System using and separates groups." on Ordering """
  namespace OrderFlow.Orders {
      using OrderFlow.Core;
      using System.Linq;

      public sealed class Demo {}
  }
""" expect GROUP_SYSTEM_USINGS at 2 fix """
  namespace OrderFlow.Orders {
      using System.Linq;

      using OrderFlow.Core;

      public sealed class Demo {}
  }
"""

test "Sorts two System usings alphabetically." on Ordering """
  namespace OrderFlow.Orders {
      using System.Linq;
      using System.Collections.Generic;

      public sealed class Demo {}
  }
""" expect SORT_USINGS at 2 fix """
  namespace OrderFlow.Orders {
      using System.Collections.Generic;
      using System.Linq;

      public sealed class Demo {}
  }
"""

test "Removes extra blank line inside the same using group." on Ordering """
  namespace OrderFlow.Orders {
      using System.Collections.Generic;

      using System.Linq;

      public sealed class Demo {}
  }
""" expect COMPACT_SAME_USING_GROUP at 2 fix """
  namespace OrderFlow.Orders {
      using System.Collections.Generic;
      using System.Linq;

      public sealed class Demo {}
  }
"""

test "Separates System and non-System groups with a blank line." on Ordering """
  namespace OrderFlow.Orders {
      using System.Linq;
      using OrderFlow.Core;

      public sealed class Demo {}
  }
""" expect SEPARATE_USING_GROUPS at 3 fix """
  namespace OrderFlow.Orders {
      using System.Linq;

      using OrderFlow.Core;

      public sealed class Demo {}
  }
"""

test "Adds a blank line after the final using before a declaration." on Ordering """
  namespace OrderFlow.Orders {
      using System.Linq;
      public sealed class Demo {}
  }
""" expect BLANK_LINE_AFTER_USINGS at 2 fix """
  namespace OrderFlow.Orders {
      using System.Linq;

      public sealed class Demo {}
  }
"""

test "Accepts grouped, sorted, indented, and spaced usings." on Ordering """
  namespace OrderFlow.Orders {
      using System.Collections.Generic;
      using System.Linq;

      using OrderFlow.Core;
      using Zeta.Tools;

      public sealed class Demo {}
  }
""" expect none
```

::: note `rspot test` runs the full multi-pass fix loop
Look closely at the third test (`Swaps System using above non-System using and separates groups.`):

- Pass 1 fires `GROUP_SYSTEM_USINGS`, swapping `OrderFlow.Core` and `System.Linq`.
- Pass 2 fires `SEPARATE_USING_GROUPS`, inserting the blank line between `System.Linq` and `OrderFlow.Core`.

Because `expect ... at N fix """..."""` checks the **converged** output after all fix passes, your test proves
the rules compose cleanly — not just one edit in isolation!
:::

## Step 4: Wire `rules.rspot`, run tests, and verify `--fix`

```rspot title="rules.rspot"
// ShipGuard · Part 11: Complete ordering & indentation suite
import "policies/shared.rspot"
import "policies/ordering.rspot"
import "policies/ordering-tests.rspot"
```

Run tests first, then apply fixes and re-check idempotency:

```sh
rspot test rules.rspot
rspot analyze rules.rspot . --fix --no-cache
rspot analyze rules.rspot . --no-cache
```

Expected results:

- **`rspot test rules.rspot`** → `Tests: 8 passed, 0 failed`
- **`rspot analyze rules.rspot . --fix --no-cache`** → `Fixed 13 issue(s) in 1 file(s).` and
  `Analyzed 2 file(s): 0 error(s), 0 warning(s), 0 info`
- Second **`rspot analyze rules.rspot . --no-cache`** → `0 error(s), 0 warning(s), 0 info` (fully idempotent!)

::: compare before="Before (OrderModule.cs)" after="After Part 11 (--fix)"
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
namespace OrderFlow.Orders {
    using System.Collections.Generic;
    using System.Linq;

    using OrderFlow.Core;
    using Zeta.Tools;

    public sealed class OrderModule {}
}
```
:::

## Ordering & indentation toolkit checklist

| Feature | Role in `policies/ordering.rspot` | Introduced in |
| --- | --- | --- |
| `define is_system_ns(ns)` | Separates `System.*` from local namespaces | [Part 9](tutorial-09-ordering-detection.md) |
| `.compact().lower() > ...` | Case-insensitive alphabetical comparison | [Part 9](tutorial-09-ordering-detection.md) |
| `not followed by (...)` | Finds final `using` touching a declaration | [Part 9](tutorial-09-ordering-detection.md) |
| `fix pair with ...` + `line_indent` | Convergent swaps preserving indent | [Part 10](tutorial-10-ordering-fixes.md) |
| `fix gap with "\n"` | Collapses stray blank lines inside the same group | [Part 10](tutorial-10-ordering-fixes.md) |
| `fix before nl "\n"` | Adds group separator with zero trailing whitespace | [Part 10](tutorial-10-ordering-fixes.md) |
| `fix after nl "\n"` | Adds blank line after the final `using` directive | [Part 10](tutorial-10-ordering-fixes.md) |
| `next_indent(header, "    ")` + `.indent(...)` | Moves file-level `using`s inside any indented namespace | Part 11 |
| Multi-pass `expect ... at N fix` | Verifies rule convergence and EOF fallback | Part 11 |

::: checkpoint ShipGuard ordering capstone complete!
You turned a complex multi-line layout convention into **6 small, readable rules** that converge cleanly in
rSpot's multi-pass `--fix` loop, cover **`fix before`**, **`fix after`**, **`line_indent(...)`**,
**`next_indent(...)`**, and **`.indent(...)`**, and pass **8 inline regression tests**. Try importing
`policies/ordering.rspot` and `policies/ordering-tests.rspot` into your Part 8 `rules.rspot` to run all 11
chapters together!
:::
