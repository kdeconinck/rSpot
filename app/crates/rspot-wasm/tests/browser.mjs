// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** End-to-end tests exercising the compiled WebAssembly through its browser API. */
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { createEngine } from "../browser.mjs";

const wasmPath = process.argv[2] ?? "target/wasm32-unknown-unknown/release/rspot_wasm.wasm";
const bytes = await readFile(wasmPath);
const engine = await createEngine(bytes);
const definition = String.raw`source txt from "**/*.txt" {
  fact Item match name:ident {
    lower = name.lower()
    flagged = name == "TODO"
    count = 1
  }
  warn NO_TODO forbid name:"TODO" message "Remove {name}." why "Finish it."
}`;

test("instantiate_core_engine_requires_no_host_imports", () => {
  // Arrange.
  const module = new WebAssembly.Module(bytes);
  // Act.
  const imports = WebAssembly.Module.imports(module);
  // Assert.
  assert.deepEqual(imports, []);
});

test("instantiate_compiled_module_returns_usable_engine", async () => {
  // Arrange.
  const module = new WebAssembly.Module(bytes);
  // Act.
  const compiled = await createEngine(module);
  // Assert.
  assert.deepEqual(compiled.analyze(definition, []), { ok: true, result: [] });
});

test("tokenize_unicode_input_preserves_byte_spans_and_unknown_ranges", () => {
  // Arrange.
  const file = { path: "a.txt", text: "é TODO" };
  // Act.
  const response = engine.tokenize(definition, file);
  // Assert.
  assert.deepEqual(response.result[0].data.tokens.at(-1), {
    id: response.result[0].data.definitions.find(item => item.pattern === 'Literal("TODO")').id,
    span: { start: 3, end: 7 }, text: "TODO",
  });
});

test("tokenize_unrecognized_input_returns_unknown_ranges", () => {
  // Arrange.
  const file = { path: "a.txt", text: "?" };
  // Act.
  const response = engine.tokenize(definition, file);
  // Assert.
  assert.deepEqual(response.result[0].data.unknown, [{ start: 0, end: 1 }]);
});

test("parse_captured_pattern_returns_match_steps_and_capture_spans", () => {
  // Arrange.
  const file = { path: "a.txt", text: "TODO" };
  // Act.
  const response = engine.parse(definition, file);
  // Assert.
  assert.deepEqual(response.result[0].data.matches, [{
    ruleId: "NO_TODO", severity: "warn", span: { start: 0, end: 4 },
    outerSpan: { start: 0, end: 4 }, reportCapture: null, wherePassed: null, isInner: false,
    captures: { name: { start: 0, end: 4 } },
    steps: [{ kind: "token", id: 1, span: { start: 0, end: 4 } }],
  }]);
});

test("parse_flat_skip_retains_skipped_steps", () => {
  // Arrange.
  const rules = 'source txt from "*.txt" { warn SKIP forbid "a" ... "b" message "skip" }';
  // Act.
  const response = engine.parse(rules, { path: "a.txt", text: "a ? b" });
  // Assert.
  assert.equal(response.result[0].data.matches[0].steps.some(step => step.kind === "skip"), true);
});

test("inspect_computed_fields_returns_typed_values_and_metadata", () => {
  // Arrange.
  const file = { path: "dir/a.txt", text: "word" };
  // Act.
  const response = engine.inspect(definition, file);
  // Assert.
  assert.deepEqual(response.result[0].data, [{
    name: "Item", path: "dir/a.txt", dir: "dir", fileName: "a.txt", ext: "txt", line: 1,
    span: { start: 0, end: 4 }, fields: { name: "word", lower: "word", flagged: false, count: 1 },
  }]);
});

test("run_tests_inline_expectations_returns_pass_and_failure_details", () => {
  // Arrange.
  const rules = `${definition}
test "passes" on txt """TODO""" expect NO_TODO at 1
test "fails" on txt """TODO""" expect none`;
  // Act.
  const response = engine.test(rules);
  // Assert.
  assert.deepEqual(response, { ok: true, result: [
    { name: "passes", passed: true, failure: null },
    { name: "fails", passed: false, failure: "Expected no diagnostics, got [NO_TODO@1]." },
  ] });
});

const joins = `source Main from "**/main.txt" { fact Entry match "TODO" }
source Companion from "**/other.txt" { fact Entry match "TODO" }
warn MISSING require Main.Entry matching Companion.Entry on (file.dir) message "Missing companion."`;

test("run_tests_multifile_join_runs_in_memory", () => {
  // Arrange.
  const rules = `${joins}
test "missing companion" { file "main.txt" = """TODO"""; expect MISSING at 1 }`;
  // Act.
  const response = engine.test(rules);
  // Assert.
  assert.deepEqual(response, { ok: true, result: [{ name: "missing companion", passed: true, failure: null }] });
});

test("analyze_unicode_positions_returns_full_diagnostic", () => {
  // Arrange.
  const files = [{ path: "a.txt", text: "é\n  TODO" }];
  // Act.
  const response = engine.analyze(definition, files);
  // Assert.
  assert.deepEqual(response, { ok: true, result: [{
    ruleId: "NO_TODO", severity: "warn", path: "a.txt", span: { start: 5, end: 9 },
    startLine: 2, startColumn: 3, endLine: 2, endColumn: 7, message: "Remove TODO.", why: "Finish it.",
    fix: null,
  }] });
});

test("analyze_cross_source_join_reports_only_missing_companions", () => {
  // Arrange.
  const files = [
    { path: "a/main.txt", text: "TODO" }, { path: "a/other.txt", text: "TODO" },
    { path: "b/main.txt", text: "TODO" },
  ];
  // Act.
  const response = engine.analyze(joins, files);
  // Assert.
  assert.deepEqual(response.result.map(item => [item.ruleId, item.path]), [["MISSING", "b/main.txt"]]);
});

test("analyze_cross_file_unique_reports_duplicate", () => {
  // Arrange.
  const rules = `source txt from "**/*.txt" { fact Item match name:ident
    error DUP unique Item by (name) message "Duplicate {name}." }`;
  // Act.
  const response = engine.analyze(rules, [{ path: "a.txt", text: "x" }, { path: "b.txt", text: "x" }]);
  // Assert.
  assert.deepEqual(response.result.map(item => item.ruleId), ["DUP"]);
});

test("analyze_source_exclusions_skip_files", () => {
  // Arrange.
  const rules = definition.replace('"**/*.txt"', '"**/*.txt" excluding "skip.txt"');
  // Act.
  const response = engine.analyze(rules, [{ path: "skip.txt", text: "TODO" }]);
  // Assert.
  assert.deepEqual(response, { ok: true, result: [] });
});

test("analyze_bundled_preset_skips_comments_and_strings", () => {
  // Arrange.
  const rules = 'source code from "*.cs" { preset csharp warn A forbid "TODO" message "todo" }';
  // Act.
  const response = engine.analyze(rules, [{ path: "a.cs", text: '// TODO\n"TODO"; TODO' }]);
  // Assert.
  assert.deepEqual(response.result.map(item => item.span), [{ start: 16, end: 20 }]);
});

test("analyze_runtime_failure_returns_subject_path_and_span", () => {
  // Arrange.
  const rules = 'source txt from "*.txt" { warn BAD forbid n:ident where n > 1 message "bad" }';
  // Act.
  const response = engine.analyze(rules, [{ path: "a.txt", text: "word" }]);
  // Assert.
  assert.deepEqual(response, { ok: false, errors: [{ kind: "evaluation", path: "a.txt",
    span: { start: 0, end: 4 }, subject: "BAD", message: "cannot compare 'word' as integer" }] });
});

test("analyze_control_characters_and_unicode_round_trip_json", () => {
  // Arrange.
  const message = 'é 😀 " \\ \n\t\r\u0000\u001f';
  const quoted = JSON.stringify(message).replace("\\u0000", "\u0000").replace("\\u001f", "\u001f");
  const rules = `source txt from "*.txt" { warn A forbid "a" message ${quoted} }`;
  // Act.
  const response = engine.analyze(rules, [{ path: "é.txt", text: "a" }]);
  // Assert.
  assert.equal(response.result[0].message, message);
});

test("tokenize_multiple_matching_sources_returns_each_plan", () => {
  // Arrange.
  const rules = `${definition}\nsource other from "*.txt" { warn A forbid "TODO" message "a" }`;
  // Act.
  const response = engine.tokenize(rules, { path: "a.txt", text: "TODO" });
  // Assert.
  assert.deepEqual(response.result.map(item => item.source), ["txt", "other"]);
});

test("analyze_large_then_small_request_reuses_instance_after_memory_growth", () => {
  // Arrange.
  engine.analyze(definition, [{ path: "a.txt", text: "?".repeat(2_000_000) }]);
  // Act.
  const response = engine.analyze(definition, [{ path: "a.txt", text: "TODO" }]);
  // Assert.
  assert.equal(response.result[0].ruleId, "NO_TODO");
});

for (const [scenario, input] of [
  ["truncated_frame", [2, 0, 0, 0, 97]],
  ["invalid_utf8", [1, 0, 0, 0, 255]],
  ["missing_fields", []],
  ["unpaired_fields", [0, 0, 0, 0]],
]) {
  test(`run_${scenario}_returns_protocol_error`, async () => {
    // Arrange.
    const { instance } = await WebAssembly.instantiate(bytes, {});
    const pointer = instance.exports.rspot_input(input.length);
    new Uint8Array(instance.exports.memory.buffer, pointer, input.length).set(input);
    // Act.
    const output = instance.exports.rspot_run();
    const response = new Uint8Array(instance.exports.memory.buffer, output, instance.exports.rspot_output_len());
    // Assert.
    assert.deepEqual(JSON.parse(new TextDecoder().decode(response)), { ok: false, errors: [{
      kind: "request", message: "Invalid length-prefixed UTF-8 request", span: null,
    }] });
  });
}
