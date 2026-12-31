// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Unit and integration tests for playground UTF-8 fix application and multi-pass convergence. */
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { createEngine } from "../../crates/rspot-wasm/browser.mjs";
import { applyAllFixes, applyEdits, applySingleFix } from "../fix.mjs";
import { shipguardPart11Workspace } from "../examples/shipguard/index.mjs";

const wasm = await readFile("target/wasm32-unknown-unknown/release/rspot_wasm.wasm");
const engine = await createEngine(wasm);

test("apply_edits_multibyte_utf8_replaces_exact_byte_span", () => {
  // Arrange.
  const source = "café Now!";
  const edits = [{ span: { start: 6, end: 9 }, replacement: "UtcNow" }];
  // Act.
  const result = applyEdits(source, edits);
  // Assert.
  assert.deepEqual(result, { content: "café UtcNow!", applied: 1, conflicts: 0 });
});

test("apply_edits_overlapping_spans_skips_conflicting_edit", () => {
  // Arrange.
  const source = "abcdef";
  const edits = [
    { span: { start: 1, end: 4 }, replacement: "XYZ" },
    { span: { start: 3, end: 5 }, replacement: "QQ" },
  ];
  // Act.
  const result = applyEdits(source, edits);
  // Assert.
  assert.deepEqual(result, { content: "aXYZef", applied: 1, conflicts: 1 });
});

test("apply_edits_noop_replacement_reports_zero_applied", () => {
  // Arrange.
  const source = "same";
  const edits = [{ span: { start: 0, end: 4 }, replacement: "same" }];
  // Act.
  const result = applyEdits(source, edits);
  // Assert.
  assert.deepEqual(result, { content: "same", applied: 0, conflicts: 0 });
});

test("apply_single_fix_matching_file_rewrites_only_targeted_file", () => {
  // Arrange.
  const workspace = { files: [{ path: "a.cs", text: "var d = DateTime.Now;" }] };
  const diagnostic = { path: "a.cs", fix: { span: { start: 17, end: 20 }, replacement: "UtcNow" } };
  // Act.
  const outcome = applySingleFix(workspace, diagnostic);
  // Assert.
  assert.deepEqual([outcome.changed, workspace.files[0].text], [true, "var d = DateTime.UtcNow;"]);
});

test("apply_all_fixes_shipguard_part_11_converges_clean_indented_module", async () => {
  // Arrange.
  const workspace = shipguardPart11Workspace();
  // Act.
  const outcome = await applyAllFixes(engine, workspace);
  // Assert.
  const moduleFile = workspace.files.find(file => file.path === "services/orders/OrderModule.cs");
  assert.equal(outcome.ok, true);
  assert.equal(outcome.appliedCount, 13);
  assert.equal(outcome.cycles.length, 0);
  assert.equal(moduleFile.text, [
    "namespace OrderFlow.Orders {",
    "    using System.Collections.Generic;",
    "    using System.Linq;",
    "",
    "    using OrderFlow.Core;",
    "    using Zeta.Tools;",
    "",
    "    public sealed class OrderModule {}",
    "}",
    "",
  ].join("\n"));
});

test("apply_all_fixes_oscillating_rules_rolls_back_file", async () => {
  // Arrange.
  const workspace = {
    definition: [
      'source s from "*.txt" {',
      '  warn A_TO_B forbid "foo" message "m" fix "bar"',
      '  warn B_TO_A forbid "bar" message "m" fix "foo"',
      "}",
    ].join("\n"),
    files: [{ path: "a.txt", text: "foo" }],
  };
  // Act.
  const outcome = await applyAllFixes(engine, workspace);
  // Assert.
  assert.deepEqual([outcome.filesUpdated, outcome.cycles, workspace.files[0].text], [0, ["a.txt"], "foo"]);
});
