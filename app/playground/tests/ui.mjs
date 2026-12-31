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
    this.nodeType = tag === "#text" ? 3 : 1;
    this.selectionStart = 0;
    this.selectionEnd = 0;
    this.scrollTop = 0;
    this.scrollLeft = 0;
    this.style = { setProperty(name, value) { this[name] = value; } };
    const classes = new Set();
    this.classList = {
      toggle(name) { if (classes.has(name)) { classes.delete(name); return false; } classes.add(name); return true; },
      remove(name) { classes.delete(name); },
    };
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
  focus() {}
  setSelectionRange(start, end) { this.selectionStart = start; this.selectionEnd = end; }
  showModal() { this.open = true; }
  close() { this.open = false; }
  getAttribute(name) { return this.attributes[name]; }
}

const bundle = await readFile("playground/dist/playground.js", "utf8");

async function loadUI(overrides = {}) {
  const nodes = new Map();
  const get = id => {
    if (!nodes.has(id)) nodes.set(id, new Node());
    return nodes.get(id);
  };
  const downloads = [];
  const document = {
    getElementById: get, createElement: tag => new Node(tag), body: new Node("body"),
    createTextNode(value) { const node = new Node("#text"); node.textContent = value; return node; },
    addEventListener() {},
  };
  get("auto-run").checked = false;
  get("example").value = "routes";
  get("example").options = [{ value: "" }, { value: "shipguard_part_1" }, { value: "shipguard_part_11" }];
  get("severity").value = "all";
  for (const [operation, label] of [
    ["analyze", "Diagnostics"], ["plan", "Plan"], ["tokenize", "Tokens"], ["parse", "Parse Tree"],
    ["inspectAll", "Facts"], ["test", "Tests"],
  ]) {
    const button = new Node("button");
    button.dataset.operation = operation;
    button.textContent = label;
    button.setAttribute("aria-pressed", String(operation === "analyze"));
    get("views").append(button);
  }
  const URL = { createObjectURL(blob) { downloads.push(blob); return "blob:workspace"; }, revokeObjectURL() {} };
  await runInNewContext(bundle, {
    document, URL, URLSearchParams, WebAssembly, TextEncoder, TextDecoder, Uint8Array, DataView, Blob,
    DecompressionStream, atob, setTimeout, clearTimeout, performance,
    location: { search: "?example=routes" },
    navigator: { clipboard: { async writeText(value) { downloads.push(value); } } },
    getComputedStyle: () => ({ lineHeight: "18px" }),
    ...overrides,
  });
  return { get, downloads };
}

function text(node) {
  return [node.textContent, ...node.children.map(text)].join(" ");
}

test("load_bundle_query_example_loads_requested_workspace", async () => {
  // Arrange.
  const location = { search: "?example=shipguard_part_1" };
  // Act.
  const { get } = await loadUI({ location });
  // Assert.
  assert.equal(get("example").value, "shipguard_part_1");
  assert.match(get("definition").value, /ShipGuard/);
});

test("load_bundle_deep_link_example_resets_dropdown_to_default", async () => {
  // Arrange.
  const location = { search: "?example=allowed_regions" };
  // Act.
  const { get } = await loadUI({ location });
  // Assert.
  assert.equal(get("example").value, "");
  assert.match(get("definition").value, /DISALLOWED_REGION/);
  assert.equal(get("example-not-found").open, undefined);
});

test("load_bundle_unknown_query_example_opens_blank_workspace_and_modal", async () => {
  // Arrange.
  const location = { search: "?example=does_not_exist" };
  // Act.
  const { get } = await loadUI({ location });
  // Assert.
  assert.equal(get("example").value, "");
  assert.equal(get("definition").value, "");
  assert.equal(get("example-not-found").open, true);
  assert.equal(get("missing-example-name").textContent, '"does_not_exist"');
});

test("click_close_example_not_found_dismisses_modal", async () => {
  // Arrange.
  const { get } = await loadUI({ location: { search: "?example=does_not_exist" } });
  // Act.
  await get("close-example-not-found").click();
  // Assert.
  assert.equal(get("example-not-found").open, false);
});

test("load_bundle_without_query_opens_blank_workspace", async () => {
  // Arrange. No fetch, network, or query parameter is provided to the bundle.
  const { get } = await loadUI({ location: { search: "" } });
  // Act.
  const output = text(get("output"));
  // Assert.
  assert.equal(get("definition").value, "");
  assert.match(output, /Start from scratch/);
});

test("load_bundle_routes_query_renders_diagnostic", async () => {
  // Arrange.
  const location = { search: "?example=routes" };
  const { get } = await loadUI({ location });
  // Act.
  const output = text(get("output"));
  // Assert.
  assert.match(output, /registered twice.*DUPLICATE_ROUTE.*routes\/users.api:6:1/);
});

test("load_routes_example_hides_suppressed_toggle_when_none_exist", async () => {
  // Arrange.
  const location = { search: "?example=routes" };
  // Act.
  const { get } = await loadUI({ location });
  // Assert.
  assert.equal(get("suppressed-toggle").hidden, true);
});

test("load_inline_suppressions_example_shows_suppressed_toggle", async () => {
  // Arrange.
  const location = { search: "?example=inline_suppressions" };
  // Act.
  const { get } = await loadUI({ location });
  // Assert.
  assert.equal(get("suppressed-toggle").hidden, false);
});

for (const [operation, expected] of [
  ["plan", /1\. Scan & extract.*api.*DUPLICATE_ROUTE/],
  ["tokenize", /Ident.*GET/], ["parse", /ROUTE_MISSING_TAG.*capture|ROUTE_MISSING_TAG.*match/],
  ["inspectAll", /Route.*verb: "GET"/], ["test", /PASS.*untagged endpoint is reported/],
]) {
  test(`click_${operation}_renders_engine_result`, async () => {
    // Arrange.
    const { get } = await loadUI({ location: { search: "?example=routes" } });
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
  assert.match(text(get("output")), /definition error.*rules.rspot:0\.\.1/);
});

test("edit_source_markup_is_rendered_as_text", async () => {
  // Arrange.
  const { get } = await loadUI();
  get("definition").value = 'source api from "**/*.api" { warn A forbid "GET" message "<img src=x onerror=alert(1)>" }';
  await get("definition").fire("input");
  // Act.
  await get("run").click();
  // Assert.
  assert.match(text(get("output")), /<img src=x onerror=alert\(1\)>/);
});

for (const operation of ["plan", "tokenize", "parse", "inspectAll", "test"]) {
  test(`edit_source_${operation}_active_refreshes_all_view_counts`, async () => {
    // Arrange.
    const { get } = await loadUI();
    await get("views").children.find(node => node.dataset.operation === operation).click();
    get("source").value = "";
    await get("source").fire("input");
    // Act.
    await get("run").click();
    // Assert.
    assert.deepEqual(["diagnostic-count", "token-count", "parse-count", "fact-count", "test-count"]
      .map(id => get(id).textContent), ["1", "0", "0", "3", "3"]);
  });
}

test("edit_definition_tokens_active_refreshes_all_view_counts", async () => {
  // Arrange.
  const { get } = await loadUI();
  await get("views").children.find(node => node.dataset.operation === "tokenize").click();
  get("definition").value = 'source api from "**/*.api" { warn A forbid "POST" message "post" }';
  await get("definition").fire("input");
  // Act.
  await get("run").click();
  // Assert.
  assert.deepEqual(["diagnostic-count", "token-count", "parse-count", "fact-count", "test-count"]
    .map(id => get(id).textContent), ["1", "1", "1", "0", "0"]);
});

test("edit_source_auto_run_tokens_active_refreshes_findings", async () => {
  // Arrange.
  let scheduled;
  const { get } = await loadUI({ setTimeout: callback => { scheduled = callback; return 1; }, clearTimeout() {} });
  await get("views").children.find(node => node.dataset.operation === "tokenize").click();
  get("auto-run").checked = true;
  get("source").value = "";
  // Act.
  await get("source").fire("input");
  await scheduled();
  // Assert.
  assert.equal(get("diagnostic-count").textContent, "1");
});

test("edit_imported_definition_tokens_active_refreshes_workspace_views", async () => {
  // Arrange.
  const { get } = await loadUI();
  const workspace = { definition: 'import "check.rspot"',
    definitions: [{ path: "check.rspot", text: 'source txt from "*.txt" { warn A forbid "a" message "a" }' }],
    files: [{ path: "a.txt", text: "a" }] };
  get("archive").files = [new Blob([exportWorkspace(workspace)])];
  await get("archive").fire("change");
  await get("views").children.find(node => node.dataset.operation === "tokenize").click();
  await get("additional-definitions").children[0].click();
  get("definition").value = 'source txt from "*.txt" { fact Item match ident warn A forbid "b" message "b" }';
  // Act.
  await get("definition").fire("input");
  await get("run").click();
  // Assert.
  assert.deepEqual(["diagnostic-count", "token-count", "parse-count", "fact-count", "test-count"]
    .map(id => get(id).textContent), ["0", "1", "1", "1", "0"]);
});

test("add_file_edit_and_switch_preserves_both_buffers", async () => {
  // Arrange.
  const { get } = await loadUI();
  get("path").value = "new.txt";
  await get("add-file").fire("submit");
  get("source").value = "New contents";
  await get("source").fire("input");
  await get("file-tree").children.find(node => node.title === "routes/users.api").click();
  // Act.
  await get("file-tree").children.find(node => node.title === "new.txt").click();
  // Assert.
  assert.equal(get("source").value, "New contents");
});

test("render_long_folder_path_sets_tooltip_and_single_line_label", async () => {
  // Arrange.
  const folder = "services/authentication/internal/very/deeply/nested/folder";
  const { get } = await loadUI();
  // Act.
  get("path").value = `${folder}/long_source_file_name.txt`;
  await get("add-file").fire("submit");
  const toggle = get("file-tree").children.find(node => node.className === "folder-label" && node.title === folder);
  // Assert.
  assert.deepEqual([toggle?.title, toggle?.children.at(-1).className, toggle?.children.at(-1).textContent],
    [folder, "file-path", folder]);
});

test("select_long_input_file_sets_breadcrumb_tooltip", async () => {
  // Arrange.
  const path = "services/authentication/internal/very/deeply/nested/folder/long_source_file_name.txt";
  const { get } = await loadUI();
  // Act.
  get("path").value = path;
  await get("add-file").fire("submit");
  // Assert.
  assert.deepEqual([get("editor-breadcrumb").textContent, get("editor-breadcrumb").title], [path, path]);
});

test("close_source_tab_hides_tab_and_keeps_file_in_workspace", async () => {
  // Arrange.
  const { get } = await loadUI();
  const tab = get("source-tabs").children.find(node => node.children[0].title === "routes/users.api");
  // Act.
  await tab.children[1].click();
  // Assert.
  assert.deepEqual([
    get("source-tabs").children.some(node => node.children[0].title === "routes/users.api"),
    get("file-tree").children.some(node => node.title === "routes/users.api"),
  ], [false, true]);
});

test("close_active_source_tab_switches_to_remaining_open_tab", async () => {
  // Arrange.
  const { get } = await loadUI();
  await get("file-tree").children.find(node => node.title === "routes/users.api").click();
  const tab = get("source-tabs").children.find(node => node.children[0].title === "routes/users.api");
  // Act.
  await tab.children[1].click();
  // Assert.
  assert.equal(get("editor-breadcrumb").textContent, "routes/orders.api");
});

test("close_last_source_tab_falls_back_to_rules_entry", async () => {
  // Arrange.
  const { get } = await loadUI();
  await get("file-tree").children.find(node => node.title === "routes/users.api").click();
  // Act.
  while (get("source-tabs").children.length) await get("source-tabs").children[0].children[1].click();
  // Assert.
  assert.equal(get("editor-breadcrumb").textContent, "rules.rspot");
});

test("reopen_closed_source_tab_from_explorer_restores_tab", async () => {
  // Arrange.
  const { get } = await loadUI();
  const tab = get("source-tabs").children.find(node => node.children[0].title === "routes/users.api");
  await tab.children[1].click();
  // Act.
  await get("file-tree").children.find(node => node.title === "routes/users.api").click();
  // Assert.
  assert.equal(get("source-tabs").children.some(node => node.children[0].title === "routes/users.api"), true);
});

test("close_active_definition_tab_switches_to_rules_entry", async () => {
  // Arrange.
  const { get } = await loadUI();
  await get("new-definition").click();
  get("path").value = "extra.rspot";
  await get("add-file").fire("submit");
  const tab = get("definition-tabs").children.find(node => node.children[0].title === "extra.rspot");
  // Act.
  await tab.children[1].click();
  // Assert.
  assert.deepEqual([
    get("editor-breadcrumb").textContent,
    get("definition-tabs").children.length,
    get("additional-definitions").children.some(node => node.title === "extra.rspot"),
  ], ["rules.rspot", 0, true]);
});

test("remove_last_file_disables_editor", async () => {
  // Arrange.
  const { get } = await loadUI();
  await get("file-tree").children.find(node => node.title === "routes/users.api").click();
  await get("remove").click();
  await get("remove").click();
  // Act.
  await get("remove").click();
  // Assert.
  assert.equal(get("source").disabled, true);
});

test("remove_last_file_disables_rename", async () => {
  // Arrange.
  const { get } = await loadUI();
  await get("file-tree").children.find(node => node.title === "routes/users.api").click();
  await get("remove").click();
  await get("remove").click();
  // Act.
  await get("remove").click();
  // Assert.
  assert.equal(get("rename-file").disabled, true);
});

test("add_file_empty_workspace_enables_rename", async () => {
  // Arrange.
  const { get } = await loadUI();
  await get("file-tree").children.find(node => node.title === "routes/users.api").click();
  for (let count = 0; count < 3; count++) await get("remove").click();
  get("path").value = "new.txt";
  // Act.
  await get("add-file").fire("submit");
  // Assert.
  assert.equal(get("rename-file").disabled, false);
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
  assert.deepEqual(workspace.files[0], { path: "routes/users.api", text: "Saved é" });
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
  assert.match(text(get("output")), /Found a.*imported.txt:1:1/);
});

test("import_invalid_zip_preserves_current_workspace", async () => {
  // Arrange.
  const { get } = await loadUI();
  get("archive").files = [new Blob(["invalid"])];
  // Act.
  await get("archive").fire("change");
  // Assert.
  assert.match(get("source").value, /User endpoints/);
});

test("filter_diagnostics_severity_hides_other_levels", async () => {
  // Arrange.
  const { get } = await loadUI();
  get("severity").value = "error";
  // Act.
  await get("severity").fire("change");
  // Assert.
  assert.equal(get("output").children.length, 1);
});

test("filter_diagnostics_unmatched_query_renders_clear_empty_state", async () => {
  // Arrange.
  const { get } = await loadUI();
  get("search").value = "no-such-rule";
  // Act.
  await get("search").fire("input");
  // Assert.
  assert.match(text(get("output")), /No matching diagnostics/);
});

test("copy_results_filtered_view_copies_complete_engine_model", async () => {
  // Arrange.
  const { get, downloads } = await loadUI();
  get("severity").value = "error";
  await get("severity").fire("change");
  // Act.
  await get("copy-results").click();
  // Assert.
  assert.equal(JSON.parse(downloads[0]).result.length, 3);
});

test("load_example_dirty_workspace_opens_confirmation", async () => {
  // Arrange.
  const { get } = await loadUI();
  get("source").value = "unsaved";
  await get("source").fire("input");
  // Act.
  await get("load-example").click();
  // Assert.
  assert.equal(get("confirm-example").open, true);
});

test("load_engine_worker_unavailable_falls_back_to_direct_analysis", async () => {
  // Arrange.
  class UnavailableWorker { constructor() { throw new Error("Workers unavailable."); } }
  // Act.
  const { get } = await loadUI({ Worker: UnavailableWorker });
  // Assert.
  assert.match(text(get("output")), /DUPLICATE_ROUTE/);
});

test("run_engine_worker_failure_later_requests_report_failure", async () => {
  // Arrange.
  class FailingWorker {
    postMessage(data) {
      queueMicrotask(() => data.bytes ? this.onmessage({ data: { id: data.id, result: true } })
        : this.onerror({ message: "Worker stopped.", preventDefault() {} }));
    }
  }
  const { get } = await loadUI({ Worker: FailingWorker });
  // Act.
  await get("run").click();
  // Assert.
  assert.equal(get("status").textContent, "Worker stopped.");
});

test("load_routes_example_hides_apply_all_fixes_button", async () => {
  // Arrange.
  const { get } = await loadUI({ location: { search: "?example=routes" } });
  // Assert.
  assert.equal(get("apply-all-fixes").hidden, true);
});

test("load_shipguard_part_11_shows_apply_all_fixes_button", async () => {
  // Arrange.
  const { get } = await loadUI({ location: { search: "?example=shipguard_part_11" } });
  // Assert.
  assert.equal(get("apply-all-fixes").hidden, false);
  assert.equal(get("apply-all-fixes").textContent, "Apply all fixes (4)");
});

test("click_apply_all_fixes_shipguard_part_11_clears_findings", async () => {
  // Arrange.
  const { get } = await loadUI({ location: { search: "?example=shipguard_part_11" } });
  // Act.
  await get("apply-all-fixes").click();
  // Assert.
  assert.equal(get("diagnostic-count").textContent, "0");
  assert.equal(get("apply-all-fixes").hidden, true);
  assert.match(get("status").textContent, /Fixed 13 issue\(s\) in 1 file\(s\)/);
});

test("click_apply_fix_on_card_updates_file_and_reruns", async () => {
  // Arrange.
  const { get } = await loadUI({ location: { search: "?example=shipguard_part_11" } });
  const findFixButton = node => node.className === "fix-action" ? node
    : node.children.map(findFixButton).find(Boolean);
  const button = findFixButton(get("output"));
  // Act.
  await button.click();
  // Assert.
  assert.match(get("status").textContent, /Applied fix for .+OrderModule\.cs/);
});

test("load_shipguard_part_11_renders_rule_tags_on_fixable_findings", async () => {
  // Arrange.
  const { get } = await loadUI({ location: { search: "?example=shipguard_part_11" } });
  const findBody = node => node.className === "diagnostic-body" ? node
    : node.children.map(findBody).find(Boolean);
  // Act.
  const body = findBody(get("output"));
  const metaIndex = body.children.findIndex(node => node.className === "diagnostic-meta");
  const whyIndex = body.children.findIndex(node => node.className === "diagnostic-why");
  const pathIndex = body.children.findIndex(node => node.className === "diagnostic-field");
  const tagsNode = body.children.at(-1);
  // Assert.
  assert.match(text(body.children[metaIndex]), /ID:.*Apply fix/);
  if (whyIndex >= 0) {
    assert.equal(whyIndex, metaIndex + 1);
    assert.match(text(body.children[whyIndex]), /^Why\?/);
    assert.equal(pathIndex, whyIndex + 1);
  } else {
    assert.equal(pathIndex, metaIndex + 1);
  }
  assert.match(text(body.children[pathIndex]), /Path:/);
  assert.equal(tagsNode.className, "diagnostic-tags");
  assert.deepEqual(tagsNode.children.map(node => node.textContent), ["Tags:", "style"]);
  assert.equal(tagsNode.children[1].className, "diagnostic-tag");
});

test("load_routes_example_orders_id_why_and_path_fields", async () => {
  // Arrange.
  const { get } = await loadUI({ location: { search: "?example=routes" } });
  const findBody = node => node.className === "diagnostic-body" ? node
    : node.children.map(findBody).find(Boolean);
  // Act.
  const body = findBody(get("output"));
  const metaIndex = body.children.findIndex(node => node.className === "diagnostic-meta");
  const whyIndex = body.children.findIndex(node => node.className === "diagnostic-why");
  const pathIndex = body.children.findIndex(node => node.className === "diagnostic-field");
  // Assert.
  assert.match(text(body.children[metaIndex]), /ID:\s*DUPLICATE_ROUTE/);
  assert.equal(whyIndex, metaIndex + 1);
  assert.match(text(body.children[whyIndex]), /Why\?/);
  assert.equal(pathIndex, whyIndex + 1);
  assert.match(text(body.children[pathIndex]), /Path:\s*routes\/users\.api:6:1/);
});

test("click_plan_on_require_any_example_renders_plain_english_and_rule", async () => {
  // Arrange.
  const { get } = await loadUI({ location: { search: "?example=require_any" } });
  // Act.
  await get("views").children.find(node => node.dataset.operation === "plan").click();
  const output = text(get("output"));
  // Assert.
  assert.match(output, /Dry run: shows what will run without scanning any files\./);
  assert.match(output, /requires at least one .* fact/);
  assert.match(output, /This suite defines 1 rule/);
});

test("click_plan_on_named_expressions_supports_step_and_global_expand", async () => {
  // Arrange.
  const { get } = await loadUI({ location: { search: "?example=named_expressions" } });
  const findAllByClass = (node, className, out = []) => {
    if (node.className === className) out.push(node);
    for (const child of node.children ?? []) findAllByClass(child, className, out);
    return out;
  };
  await get("views").children.find(node => node.dataset.operation === "plan").click();
  // Act — click the first call chip (component_name -> normalize_dots -> replace).
  const initialChips = findAllByClass(get("output"), "plan-call-chip");
  assert.match(text(initialChips[0]), /component_name\(file\.dir\.last\("\/"\)\)/);
  await initialChips[0].click();
  const afterStepOne = findAllByClass(get("output"), "plan-call-chip");
  const hasNested = afterStepOne.some(node => /normalize_dots\(/.test(text(node)));
  // Act — click the global Expand all button, then Collapse all.
  const globalBtn = findAllByClass(get("output"), "plan-exp-global-btn")[0];
  await globalBtn.click();
  const expandedText = text(get("output"));
  await globalBtn.click();
  // Assert.
  assert.equal(hasNested, true);
  assert.equal(globalBtn.textContent, "Expand all");
  assert.match(expandedText, /file\.dir\.last\("\/"\)\.lower\(\)\.replace\("\.", "_"\)/);
});
