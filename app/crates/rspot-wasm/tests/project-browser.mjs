// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Multi-definition requests through the actual WASM protocol and public browser wrapper. */
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { createEngine } from "../browser.mjs";

const wasmPath = process.argv[2] ?? "target/wasm32-unknown-unknown/release/rspot_wasm.wasm";
const bytes = await readFile(wasmPath);
const engine = await createEngine(bytes);
const rules = `source txt from "**/*.txt" {
  fact Item match name:ident
  warn A forbid "a" message "found"
}`;

function project() {
  return { entry: "rules.rspot", files: [
    { path: "rules.rspot", text: 'import "rules/checks.rspot"\ntest "imported" on txt """a""" expect A at 1' },
    { path: "rules/checks.rspot", text: rules },
  ] };
}

test("analyze_project_imported_rule_emits_diagnostic", () => {
  // Arrange.
  const definition = project();
  // Act.
  const response = engine.analyze(definition, [{ path: "a.txt", text: "a" }]);
  // Assert.
  assert.deepEqual(response.result.map(item => item.ruleId), ["A"]);
});

for (const [operation, select, expected] of [
  ["tokenize", data => data.tokens.map(item => item.text), ["a"]],
  ["parse", data => data.matches.map(item => item.ruleId), ["A"]],
  ["inspect", data => data.map(item => item.name), ["Item"]],
]) {
  test(`${operation}_project_imported_source_returns_model`, () => {
    // Arrange.
    const definition = project();
    // Act.
    const response = engine[operation](definition, { path: "a.txt", text: "a" });
    // Assert.
    assert.deepEqual(select(response.result[0].data), expected);
  });
}

test("run_tests_project_uses_imported_source", () => {
  // Arrange.
  const definition = project();
  // Act.
  const response = engine.test(definition);
  // Assert.
  assert.deepEqual(response, { ok: true, result: [{ name: "imported", passed: true, failure: null }] });
});

test("analyze_project_invalid_import_retains_original_path_and_span", () => {
  // Arrange.
  const definition = project();
  definition.files[1].text = "@";
  // Act.
  const response = engine.analyze(definition, []);
  // Assert.
  assert.deepEqual(response.errors.map(item => [item.kind, item.path, item.span]),
    [["definition", "rules/checks.rspot", { start: 0, end: 1 }]]);
});

test("analyze_project_non_string_content_rejects_argument", () => {
  // Arrange.
  const definition = project();
  definition.files[1].text = 1;
  // Act.
  const act = () => engine.analyze(definition, []);
  // Assert.
  assert.throws(act, TypeError);
});

for (const count of ["bad", "2", "9999999999999999999999999999"]) {
  test(`run_project_${count === "bad" ? "invalid" : count === "2" ? "missing" : "overflow"}_count_returns_error`,
    async () => {
      // Arrange.
      const { instance } = await WebAssembly.instantiate(bytes, {});
      const encoder = new TextEncoder();
      const parts = [`project/${count}/analyze`, "rules.rspot", "rules.rspot", rules].map(part => encoder.encode(part));
      const size = parts.reduce((sum, part) => sum + part.length + 4, 0);
      let pointer = instance.exports.rspot_input(size);
      for (const part of parts) {
        new DataView(instance.exports.memory.buffer).setUint32(pointer, part.length, true);
        new Uint8Array(instance.exports.memory.buffer, pointer + 4, part.length).set(part);
        pointer += part.length + 4;
      }
      // Act.
      const output = instance.exports.rspot_run();
      const response = JSON.parse(new TextDecoder().decode(new Uint8Array(instance.exports.memory.buffer,
        output, instance.exports.rspot_output_len())));
      // Assert.
      assert.equal(response.errors[0].kind, "request");
    });
}
