// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Workspace and archive behavior through the public playground APIs and compiled wasm. */
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { createEngine } from "../../crates/rspot-wasm/browser.mjs";
import {
  starterWorkspace, normalizePath, addDefinition, addFile, runOperation, writeDefinition,
} from "../workspace.mjs";
import { exportWorkspace, importWorkspace } from "../archive.mjs";

const wasm = await readFile("target/wasm32-unknown-unknown/release/rspot_wasm.wasm");
const engine = await createEngine(wasm);

test("starter_workspace_analyze_reports_demo_finding", () => {
  // Arrange.
  const workspace = starterWorkspace();
  // Act.
  const response = runOperation(engine, "analyze", workspace, 0);
  // Assert.
  assert.deepEqual(response.result.map(item => [item.ruleId, item.startLine]), [["NO_TODO", 2]]);
});

test("normalize_path_backslashes_returns_portable_path", () => {
  // Arrange.
  const path = " dir\\notes.txt ";
  // Act.
  const normalized = normalizePath(path);
  // Assert.
  assert.equal(normalized, "dir/notes.txt");
});

for (const [scenario, path] of [
  ["empty", ""], ["absolute", "/etc/passwd"], ["parent", "../a"], ["traversal", "a/../b"],
  ["empty_segment", "a//b"], ["drive", "C:\\a"], ["null", "a\0b"],
]) {
  test(`normalize_path_${scenario}_rejects_invalid_path`, () => {
    // Arrange.
    const input = path;
    // Act.
    const act = () => normalizePath(input);
    // Assert.
    assert.throws(act, /relative file path/);
  });
}

test("add_file_new_path_preserves_existing_files", () => {
  // Arrange.
  const workspace = starterWorkspace();
  // Act.
  addFile(workspace, "dir/a.txt", "é");
  // Assert.
  assert.deepEqual(workspace.files.map(file => file.path), ["notes.txt", "dir/a.txt"]);
});

test("add_file_duplicate_normalized_path_rejects_overwrite", () => {
  // Arrange.
  const workspace = starterWorkspace();
  addFile(workspace, "dir/a.txt");
  // Act.
  const act = () => addFile(workspace, "dir\\a.txt");
  // Assert.
  assert.throws(act, /already exists/);
});

test("add_definition_new_path_links_entry_import", () => {
  // Arrange.
  const workspace = starterWorkspace();
  // Act.
  addDefinition(workspace, { path: "checks/new.rspot" });
  // Assert.
  assert.ok(workspace.definition.startsWith('import "checks/new.rspot"\n'));
});

test("add_definition_duplicate_path_rejects_overwrite", () => {
  // Arrange.
  const workspace = starterWorkspace();
  addDefinition(workspace, { path: "a.rspot" });
  // Act.
  const act = () => addDefinition(workspace, { path: "a.rspot" });
  // Assert.
  assert.throws(act, /already exists/);
});

test("add_definition_entry_path_rejects_overwrite", () => {
  // Arrange.
  const workspace = starterWorkspace();
  // Act.
  const act = () => addDefinition(workspace, { path: "rules.rspot" });
  // Assert.
  assert.throws(act, /already exists/);
});

test("add_definition_non_rule_extension_rejects_path", () => {
  // Arrange.
  const workspace = starterWorkspace();
  // Act.
  const act = () => addDefinition(workspace, { path: "a.txt" });
  // Assert.
  assert.throws(act, /\.rspot extension/);
});

test("add_definition_similar_filenames_create_distinct_source_names", () => {
  // Arrange.
  const workspace = starterWorkspace();
  addDefinition(workspace, { path: "a-b.rspot" });
  // Act.
  addDefinition(workspace, { path: "a_b.rspot" });
  const response = runOperation(engine, "analyze", workspace, 0);
  // Assert.
  assert.equal(response.ok, true);
});

test("write_definition_imported_file_preserves_entry", () => {
  // Arrange.
  const workspace = starterWorkspace();
  addDefinition(workspace, { path: "a.rspot" });
  const entry = workspace.definition;
  // Act.
  writeDefinition(workspace, "a.rspot", "updated");
  // Assert.
  assert.deepEqual([workspace.definition, workspace.definitions[0].text], [entry, "updated"]);
});

test("run_operation_analyze_includes_every_file", () => {
  // Arrange.
  const workspace = starterWorkspace();
  addFile(workspace, "b.txt", "TODO");
  // Act.
  const response = runOperation(engine, "analyze", workspace, 0);
  // Assert.
  assert.deepEqual(response.result.map(item => item.path), ["b.txt", "notes.txt"]);
});

for (const [operation, select] of [
  ["tokenize", data => data.tokens.map(token => token.text)],
  ["parse", data => data.matches.map(match => match.ruleId)],
  ["inspect", data => data.map(fact => fact.fields.name)],
]) {
  test(`run_operation_${operation}_uses_active_file`, () => {
    // Arrange.
    const workspace = starterWorkspace();
    addFile(workspace, "other.txt", "TODO");
    // Act.
    const response = runOperation(engine, operation, workspace, 1);
    // Assert.
    assert.deepEqual(select(response.result[0].data), [operation === "parse" ? "NO_TODO" : "TODO"]);
  });
}

test("run_operation_test_runs_inline_expectation", () => {
  // Arrange.
  const workspace = starterWorkspace();
  // Act.
  const response = runOperation(engine, "test", workspace, 0);
  // Assert.
  assert.equal(response.result[0].passed, true);
});

test("run_operation_empty_workspace_debug_reports_missing_selection", () => {
  // Arrange.
  const workspace = { definition: "", files: [] };
  // Act.
  const act = () => runOperation(engine, "parse", workspace, 0);
  // Assert.
  assert.throws(act, /select a file/);
});

test("run_operation_multiple_definitions_analyzes_imported_rule", () => {
  // Arrange.
  const workspace = starterWorkspace();
  addDefinition(workspace, { path: "extra.rspot",
    text: 'source other from "*.txt" { error EXTRA forbid "TODO" message "extra" }' });
  // Act.
  const response = runOperation(engine, "analyze", workspace, 0);
  // Assert.
  assert.deepEqual(response.result.map(item => item.ruleId).sort(), ["EXTRA", "NO_TODO"]);
});

test("export_workspace_unicode_files_round_trips_zip", async () => {
  // Arrange.
  const workspace = starterWorkspace();
  addFile(workspace, "nested/é.txt", "😀\n\0");
  // Act.
  const restored = await importWorkspace(exportWorkspace(workspace));
  // Assert.
  assert.deepEqual(restored, workspace);
});

test("export_workspace_empty_files_round_trips_zip", async () => {
  // Arrange.
  const workspace = { definition: "", files: [] };
  // Act.
  const restored = await importWorkspace(exportWorkspace(workspace));
  // Assert.
  assert.deepEqual(restored, workspace);
});

test("export_workspace_imported_definitions_round_trip_paths_and_contents", async () => {
  // Arrange.
  const workspace = starterWorkspace();
  addDefinition(workspace, { path: "checks/é.rspot",
    text: 'source extra from "*.txt" { info NOTE forbid "Hello" message "note" }' });
  // Act.
  const restored = await importWorkspace(exportWorkspace(workspace));
  // Assert.
  assert.deepEqual(restored, workspace);
});

test("export_workspace_imported_rules_remain_executable_after_round_trip", async () => {
  // Arrange.
  const workspace = starterWorkspace();
  addDefinition(workspace, { path: "extra.rspot",
    text: 'source other from "*.txt" { error EXTRA forbid "TODO" message "extra" }' });
  // Act.
  const restored = await importWorkspace(exportWorkspace(workspace));
  const response = runOperation(engine, "analyze", restored, 0);
  // Assert.
  assert.deepEqual(response.result.map(item => item.ruleId).sort(), ["EXTRA", "NO_TODO"]);
});

test("export_workspace_too_many_files_rejects_archive", () => {
  // Arrange.
  const workspace = { definition: "", files: Array.from({ length: 100 }, (_, i) => ({ path: `${i}`, text: "" })) };
  // Act.
  const act = () => exportWorkspace(workspace);
  // Assert.
  assert.throws(act, /99 additional definition or source files/);
});

test("import_workspace_standard_deflated_zip_restores_unicode", async () => {
  // Arrange. Fixture produced by Python zipfile, rather than the playground exporter.
  const fixture = "UEsDBBQAAAAIALFtnF3atmTIQgAAAEIAAAALAAAAcnVsZXMucnNwb3Qrzi8tSk5VKKkoUUgrys9VUNLS0tfS"
    + "A3KVFKoVyhOL8hQcFdLyi5IyUxSUQvxd/JUUclOLixPTUxWUSvJT8pUUagFQSwMEFAAACAgAsW2cXRp4iJILAAAACQAA"
    + "AAwAAABmaWxlcy/DqS50eHQL8XfxV/gwf0YDAFBLAQIUAxQAAAAIALFtnF3atmTIQgAAAEIAAAALAAAAAAAAAAAAAACAAQAA"
    + "AABydWxlcy5yc3BvdFBLAQIUAxQAAAgIALFtnF0aeIiSCwAAAAkAAAAMAAAAAAAAAAAAAACAAWsAAABmaWxlcy/DqS50eHRQSwUG"
    + "AAAAAAIAAgBzAAAAoAAAAAAA";
  // Act.
  const workspace = await importWorkspace(Buffer.from(fixture, "base64"));
  // Assert.
  assert.deepEqual(workspace.files, [{ path: "é.txt", text: "TODO 😀" }]);
});

test("import_workspace_missing_directory_rejects_truncated_zip", async () => {
  // Arrange.
  const bytes = exportWorkspace(starterWorkspace()).subarray(0, 40);
  // Act.
  const response = importWorkspace(bytes);
  // Assert.
  await assert.rejects(response, /Cannot import ZIP/);
});

test("import_workspace_corrupt_contents_rejects_checksum", async () => {
  // Arrange.
  const bytes = exportWorkspace(starterWorkspace());
  bytes[41] ^= 1;
  // Act.
  const response = importWorkspace(bytes);
  // Assert.
  await assert.rejects(response, /checksum/);
});

test("import_workspace_duplicate_entries_rejects_overwrite", async () => {
  // Arrange.
  const workspace = { definition: "", files: [{ path: "a", text: "" }, { path: "b", text: "" }] };
  const bytes = exportWorkspace(workspace);
  const needle = new TextEncoder().encode("files/b");
  for (let offset = 0; offset < bytes.length - needle.length; offset++) {
    if (needle.every((byte, i) => bytes[offset + i] === byte)) bytes[offset + 6] = 97;
  }
  // Act.
  const response = importWorkspace(bytes);
  // Assert.
  await assert.rejects(response, /Duplicate ZIP path/);
});

test("import_workspace_traversal_entry_rejects_unsafe_path", async () => {
  // Arrange.
  const bytes = exportWorkspace({ definition: "", files: [{ path: "aa/b", text: "" }] });
  const needle = new TextEncoder().encode("files/aa/b");
  for (let offset = 0; offset < bytes.length - needle.length; offset++) {
    if (needle.every((byte, i) => bytes[offset + i] === byte)) bytes.set([46, 46], offset + 6);
  }
  // Act.
  const response = importWorkspace(bytes);
  // Assert.
  await assert.rejects(response, /relative file path/);
});

test("import_workspace_round_trip_preserves_cross_file_join_behavior", async () => {
  // Arrange.
  const workspace = {
    definition: `source Main from "**/main.txt" { fact Entry match "TODO" }
source Companion from "**/other.txt" { fact Entry match "TODO" }
warn MISSING require Main.Entry matching Companion.Entry on (file.dir) message "Missing companion."`,
    files: [{ path: "a/main.txt", text: "TODO" }, { path: "b/main.txt", text: "TODO" },
      { path: "b/other.txt", text: "TODO" }],
  };
  // Act.
  const response = runOperation(engine, "analyze", await importWorkspace(exportWorkspace(workspace)), 0);
  // Assert.
  assert.deepEqual(response.result.map(item => [item.ruleId, item.path]), [["MISSING", "a/main.txt"]]);
});
