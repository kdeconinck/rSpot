// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Bundled UI event tests with a minimal DOM adapter and the actual embedded WebAssembly engine. */
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { runInNewContext } from "node:vm";
import { exportWorkspace, importWorkspace } from "../archive.mjs";

class Node {
  constructor(tag = "div") {
    this.tag = tag;
    this.children = [];
    this.dataset = {};
    this.attributes = {};
    this.listeners = {};
    this.value = "";
    this.textContent = "";
  }
  append(...nodes) { this.children.push(...nodes); }
  replaceChildren(...nodes) { this.children = nodes; }
  setAttribute(name, value) { this.attributes[name] = value; }
  addEventListener(name, callback) { this.listeners[name] = callback; }
  querySelectorAll() { return this.children; }
  querySelector() { return this.children.find(node => node.attributes["aria-pressed"] === "true"); }
  async fire(name) { await this.listeners[name]?.({ preventDefault() {} }); }
  click() { return this.fire("click"); }
}

const bundle = await readFile("playground/dist/playground.js", "utf8");

async function loadUI() {
  const nodes = new Map();
  const get = id => {
    if (!nodes.has(id)) nodes.set(id, new Node());
    return nodes.get(id);
  };
  const downloads = [];
  const document = { getElementById: get, createElement: tag => new Node(tag) };
  for (const [operation, label] of [
    ["analyze", "Diagnostics"], ["tokenize", "Tokens"], ["parse", "Parse Tree"],
    ["inspect", "Facts"], ["test", "Tests"],
  ]) {
    const button = new Node("button");
    button.dataset.operation = operation;
    button.textContent = label;
    button.setAttribute("aria-pressed", String(operation === "analyze"));
    get("views").append(button);
  }
  const URL = { createObjectURL(blob) { downloads.push(blob); return "blob:workspace"; }, revokeObjectURL() {} };
  await runInNewContext(bundle, {
    document, URL, WebAssembly, TextEncoder, TextDecoder, Uint8Array, DataView, Blob, DecompressionStream,
    atob, setTimeout: callback => callback(),
  });
  return { get, downloads };
}

function text(node) {
  return [node.textContent, ...node.children.map(text)].join(" ");
}

test("load_bundle_offline_starter_renders_diagnostic", async () => {
  // Arrange. No fetch, network, or module loader is provided to the bundle.
  const { get } = await loadUI();
  // Act.
  const output = text(get("output"));
  // Assert.
  assert.match(output, /NO_TODO.*notes.txt:2:1.*Remove TODO.*Finish the work/);
});

for (const [operation, expected] of [
  ["tokenize", /Literal.*TODO/], ["parse", /Parse tree.*matches.*NO_TODO/],
  ["inspect", /Facts.*Item.*name.*TODO/], ["test", /PASS.*finds TODO/],
]) {
  test(`click_${operation}_renders_engine_result`, async () => {
    // Arrange.
    const { get } = await loadUI();
    // Act.
    await get("views").children.find(node => node.dataset.operation === operation).click();
    // Assert.
    assert.match(text(get("output")), expected);
  });
}

test("edit_definition_invalid_syntax_renders_located_error", async () => {
  // Arrange.
  const { get } = await loadUI();
  get("definition").value = "@";
  await get("definition").fire("input");
  // Act.
  await get("run").click();
  // Assert.
  assert.match(text(get("output")), /definition.*rules.rspot.*0\.\.1/);
});

test("edit_source_markup_is_rendered_as_text", async () => {
  // Arrange.
  const { get } = await loadUI();
  get("definition").value = 'source txt from "*.txt" { warn A forbid "TODO" message "<img src=x onerror=alert(1)>" }';
  await get("definition").fire("input");
  // Act.
  await get("run").click();
  // Assert.
  assert.match(text(get("output")), /<img src=x onerror=alert\(1\)>/);
});

test("add_file_edit_and_switch_preserves_both_buffers", async () => {
  // Arrange.
  const { get } = await loadUI();
  get("path").value = "new.txt";
  await get("add-file").fire("submit");
  get("source").value = "New contents";
  await get("source").fire("input");
  get("files").value = "0";
  await get("files").fire("change");
  // Act.
  get("files").value = "1";
  await get("files").fire("change");
  // Assert.
  assert.equal(get("source").value, "New contents");
});

test("remove_last_file_disables_editor", async () => {
  // Arrange.
  const { get } = await loadUI();
  // Act.
  await get("remove").click();
  // Assert.
  assert.equal(get("source").disabled, true);
});

test("export_edited_workspace_downloads_restorable_zip", async () => {
  // Arrange.
  const { get, downloads } = await loadUI();
  get("source").value = "Saved é";
  await get("source").fire("input");
  // Act.
  await get("export").click();
  const workspace = await importWorkspace(new Uint8Array(await downloads[0].arrayBuffer()));
  // Assert.
  assert.deepEqual(workspace.files, [{ path: "notes.txt", text: "Saved é" }]);
});

test("import_workspace_zip_replaces_editors_and_runs_analysis", async () => {
  // Arrange.
  const { get } = await loadUI();
  const imported = { definition: 'source txt from "*.txt" { warn A forbid "a" message "Found a" }',
    files: [{ path: "imported.txt", text: "a" }] };
  get("archive").files = [new Blob([exportWorkspace(imported)])];
  // Act.
  await get("archive").fire("change");
  // Assert.
  assert.match(text(get("output")), /imported.txt:1:1.*Found a/);
});

test("import_invalid_zip_preserves_current_workspace", async () => {
  // Arrange.
  const { get } = await loadUI();
  get("archive").files = [new Blob(["invalid"])];
  // Act.
  await get("archive").fire("change");
  // Assert.
  assert.equal(get("source").value, "Hello\nTODO\n");
});
