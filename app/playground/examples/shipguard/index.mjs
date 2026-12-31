// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Workspace builders for ShipGuard Start and tutorial Parts 1-11. */
import { orderFlowFiles } from "./repo.mjs";
import { SHIPGUARD_START_ENTRY, SHARED_MODULE, PART1_SOURCE } from "./modules.mjs";
import { LEXICAL_MODULE, PATTERNS_MODULE, EXPRESSIONS_MODULE } from "./modules.mjs";
import { FACTS_MODULE, FACTS_JOINS, GRAPHS_MODULE, GRAPHS_RULES, TESTS_MODULE } from "./modules.mjs";
import { ORDERING_DETECT_MODULE, ORDERING_FIXES_MODULE, ORDERING_MODULE } from "./modules.mjs";
import { ORDERING_TESTS_MODULE } from "./modules.mjs";

function makeWorkspace(entryLines, definitions) {
  return {
    definition: entryLines.join("\n") + "\n",
    definitions,
    files: orderFlowFiles(),
  };
}

/** Starting point: complete OrderFlow repo with minimal starter rule. */
export function shipguardStartWorkspace() {
  return {
    definition: SHIPGUARD_START_ENTRY,
    files: orderFlowFiles(),
  };
}

/** Part 1: Modular imports, file sets, excluding, and define helpers. */
export function shipguardPart1Workspace() {
  return makeWorkspace(
    [
      "// ShipGuard · Part 1: Suites, file sets & sources",
      'import "policies/shared.rspot"',
      'import "policies/foundation.rspot"',
    ],
    [
      { path: "policies/shared.rspot", text: SHARED_MODULE },
      { path: "policies/foundation.rspot", text: PART1_SOURCE },
    ],
  );
}

/** Part 2: Presets, doc_comment, string interpolations, built-ins, custom tokens. */
export function shipguardPart2Workspace() {
  return makeWorkspace(
    [
      "// ShipGuard · Part 2: Lexical surface, presets & tokens",
      'import "policies/shared.rspot"',
      'import "policies/lexical.rspot"',
    ],
    [
      { path: "policies/shared.rspot", text: SHARED_MODULE },
      { path: "policies/lexical.rspot", text: LEXICAL_MODULE },
    ],
  );
}

/** Part 3: Shared patterns, lookarounds, nested match, report, and auto-fixes. */
export function shipguardPart3Workspace() {
  return makeWorkspace(
    [
      "// ShipGuard · Part 3: Patterns, captures & auto-fixes",
      'import "policies/shared.rspot"',
      'import "policies/patterns.rspot"',
    ],
    [
      { path: "policies/shared.rspot", text: SHARED_MODULE },
      { path: "policies/patterns.rspot", text: PATTERNS_MODULE },
    ],
  );
}

/** Part 4: Operators, quantifiers, has_comment, and string helpers. */
export function shipguardPart4Workspace() {
  return makeWorkspace(
    [
      "// ShipGuard · Part 4: Expressions, quantifiers & string helpers",
      'import "policies/shared.rspot"',
      'import "policies/expressions.rspot"',
    ],
    [
      { path: "policies/shared.rspot", text: SHARED_MODULE },
      { path: "policies/expressions.rspot", text: EXPRESSIONS_MODULE },
    ],
  );
}

/** Part 5: Facts, nested match, per file, unique, joins, unless, require any. */
export function shipguardPart5Workspace() {
  return makeWorkspace(
    [
      "// ShipGuard · Part 5: Facts, uniqueness & joins",
      'import "policies/shared.rspot"',
      'import "policies/facts.rspot"',
      "",
      FACTS_JOINS,
    ],
    [
      { path: "policies/shared.rspot", text: SHARED_MODULE },
      { path: "policies/facts.rspot", text: FACTS_MODULE },
    ],
  );
}

/** Part 6: group, sum, resolve, derive join/left join, transitive, union. */
export function shipguardPart6Workspace() {
  return makeWorkspace(
    [
      "// ShipGuard · Part 6: Derived graphs, transitive closure & aggregation",
      'import "policies/shared.rspot"',
      'import "policies/graphs.rspot"',
      "",
      GRAPHS_RULES,
    ],
    [
      { path: "policies/shared.rspot", text: SHARED_MODULE },
      { path: "policies/graphs.rspot", text: GRAPHS_MODULE },
    ],
  );
}

/** Part 7: Complete inline test matrix and 5-stage debugging workflow. */
export function shipguardPart7Workspace() {
  return makeWorkspace(
    [
      "// ShipGuard · Part 7: Testing, debugging & playground workflow",
      'import "policies/shared.rspot"',
      'import "policies/lexical.rspot"',
      'import "policies/facts.rspot"',
      'import "policies/tests.rspot"',
      "",
      FACTS_JOINS,
    ],
    [
      { path: "policies/shared.rspot", text: SHARED_MODULE },
      { path: "policies/lexical.rspot", text: LEXICAL_MODULE },
      { path: "policies/facts.rspot", text: FACTS_MODULE },
      { path: "policies/tests.rspot", text: TESTS_MODULE },
    ],
  );
}

/** Part 8: Full production ShipGuard suite with suppressions, tags, and all rules. */
export function shipguardPart8Workspace() {
  return makeWorkspace(
    [
      "// ShipGuard · Part 8: Complete polyglot policy suite",
      'import "policies/shared.rspot"',
      'import "policies/foundation.rspot"',
      'import "policies/lexical.rspot"',
      'import "policies/patterns.rspot"',
      'import "policies/expressions.rspot"',
      'import "policies/facts.rspot"',
      'import "policies/graphs.rspot"',
      'import "policies/tests.rspot"',
      "",
      FACTS_JOINS,
      "",
      GRAPHS_RULES,
    ],
    [
      { path: "policies/shared.rspot", text: SHARED_MODULE },
      { path: "policies/foundation.rspot", text: PART1_SOURCE },
      { path: "policies/lexical.rspot", text: LEXICAL_MODULE },
      { path: "policies/patterns.rspot", text: PATTERNS_MODULE },
      { path: "policies/expressions.rspot", text: EXPRESSIONS_MODULE },
      { path: "policies/facts.rspot", text: FACTS_MODULE },
      { path: "policies/graphs.rspot", text: GRAPHS_MODULE },
      { path: "policies/tests.rspot", text: TESTS_MODULE },
    ],
  );
}

/** Part 9: Detecting using order, grouping, and spacing violations before adding fixes. */
export function shipguardPart9Workspace() {
  return makeWorkspace(
    [
      "// ShipGuard · Part 9: Detecting order & group violations",
      'import "policies/shared.rspot"',
      'import "policies/ordering.rspot"',
    ],
    [
      { path: "policies/shared.rspot", text: SHARED_MODULE },
      { path: "policies/ordering.rspot", text: ORDERING_DETECT_MODULE },
    ],
  );
}

/** Part 10: Iterative swap fixes, line_indent, fix before, and fix after. */
export function shipguardPart10Workspace() {
  return makeWorkspace(
    [
      "// ShipGuard · Part 10: Swaps, line_indent, fix before & fix after",
      'import "policies/shared.rspot"',
      'import "policies/ordering.rspot"',
    ],
    [
      { path: "policies/shared.rspot", text: SHARED_MODULE },
      { path: "policies/ordering.rspot", text: ORDERING_FIXES_MODULE },
    ],
  );
}

/** Part 11: Indentation-aware rewrites with next_indent, .indent(), and multi-pass tests. */
export function shipguardPart11Workspace() {
  return makeWorkspace(
    [
      "// ShipGuard · Part 11: Complete ordering & indentation suite",
      'import "policies/shared.rspot"',
      'import "policies/ordering.rspot"',
      'import "policies/ordering-tests.rspot"',
    ],
    [
      { path: "policies/shared.rspot", text: SHARED_MODULE },
      { path: "policies/ordering.rspot", text: ORDERING_MODULE },
      { path: "policies/ordering-tests.rspot", text: ORDERING_TESTS_MODULE },
    ],
  );
}
