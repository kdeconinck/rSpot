// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Real Chromium interaction checks; Playwright is optional test tooling, never a playground dependency. */
import assert from "node:assert/strict";
import { mkdir, readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { after, test } from "node:test";
import { exportWorkspace, importWorkspace } from "../archive.mjs";

const provider = process.argv[2] ? pathToFileURL(resolve(process.argv[2])).href : "playwright";
const { chromium } = await import(provider);
const browser = await chromium.launch({ headless: true });
after(() => browser.close());
const url = pathToFileURL(resolve("playground/dist/index.html")).href;

async function openPage(t, viewport = { width: 1440, height: 1000 }) {
  const context = await browser.newContext({ viewport, offline: true });
  t.after(() => context.close());
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  t.after(() => assert.deepEqual(errors, [], "The browser reported an uncaught exception."));
  await page.goto(url);
  await page.waitForFunction(() => document.getElementById("status").textContent.startsWith("Analysis complete"));
  return page;
}

async function importProject(page, workspace) {
  await page.locator("#archive").setInputFiles({ name: "workspace.zip", mimeType: "application/zip",
    buffer: Buffer.from(exportWorkspace(workspace)) });
  await page.waitForFunction(path => document.getElementById("file-label").textContent === path,
    workspace.files[0]?.path);
  await page.waitForFunction(() => document.getElementById("status").textContent.startsWith("Analysis complete"));
}

test("open_file_url_offline_uses_worker_and_reports_real_findings", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  const summary = await page.locator("#result-summary").innerText();
  // Assert.
  assert.deepEqual([page.workers().length, summary, await page.locator(".diagnostic").count()],
    [1, "1 error · 2 warnings · 0 info", 3]);
});

for (const [operation, selector] of [
  ["tokenize", ".result-table"], ["parse", ".match-tree"], ["inspect", ".fact-node"], ["test", ".test-result"],
]) {
  test(`switch_view_${operation}_renders_results`, async t => {
    // Arrange.
    const page = await openPage(t);
    // Act.
    await page.locator(`[data-operation="${operation}"]`).click();
    await page.locator(`#output ${selector}`).first().waitFor();
    // Assert.
    assert.ok(await page.locator(`#output ${selector}`).count() > 0);
  });
}

test("click_diagnostic_other_file_selects_exact_source_span", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await page.getByRole("button", { name: "routes/health.api:3:1", exact: true }).click();
  // Assert.
  assert.deepEqual(await page.locator("#source").evaluate(input => [
    document.getElementById("file-label").textContent,
    input.value.slice(input.selectionStart, input.selectionEnd),
  ]), ["routes/health.api", 'GET "/health".WithGroupName("v1")']);
});

test("filter_diagnostics_severity_and_query_combine", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await page.locator("#severity").selectOption("warn");
  await page.locator("#search").fill("/health");
  // Assert.
  assert.deepEqual([await page.locator(".diagnostic").count(),
    await page.locator(".diagnostic-location").innerText()], [1, "routes/health.api:3:1"]);
});

test("edit_source_auto_run_replaces_stale_findings", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await page.locator("#context-file").selectOption("0");
  await page.locator("#source").fill('GET "/users".WithTags("Users")');
  await page.waitForFunction(() => document.getElementById("diagnostic-count").textContent === "1");
  // Assert.
  assert.match(await page.locator("#output").innerText(), /GET \/health/);
});

test("edit_definition_invalid_rule_error_navigates_to_definition", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await page.locator("#definition").fill("@");
  await page.getByRole("button", { name: "rules.rspot:0..1", exact: true }).click();
  // Assert.
  assert.equal(await page.locator("#definition").evaluate(input =>
    input.value.slice(input.selectionStart, input.selectionEnd)), "@");
});

test("keyboard_run_auto_disabled_updates_results", async t => {
  // Arrange.
  const page = await openPage(t);
  await page.locator("#auto-run").uncheck();
  await page.locator("#context-file").selectOption("0");
  await page.locator("#source").fill("");
  // Act.
  await page.locator("#source").press("Control+Enter");
  await page.waitForFunction(() => document.getElementById("diagnostic-count").textContent === "1");
  // Assert.
  assert.equal(await page.locator(".diagnostic").count(), 1);
});

test("keyboard_indent_and_outdent_preserves_text", async t => {
  // Arrange.
  const page = await openPage(t);
  await page.locator("#auto-run").uncheck();
  await page.locator("#context-file").selectOption("0");
  await page.locator("#source").fill("GET");
  await page.locator("#source").press("Control+Home");
  // Act.
  await page.locator("#source").press("Tab");
  const indented = await page.locator("#source").inputValue();
  await page.locator("#source").press("Shift+Tab");
  // Assert.
  assert.deepEqual([indented, await page.locator("#source").inputValue()], ["  GET", "GET"]);
});

test("navigate_unicode_diagnostic_selects_correct_utf16_range", async t => {
  // Arrange.
  const page = await openPage(t);
  await importProject(page, { definition: 'source txt from "*.txt" { warn A forbid "TODO" message "todo" }',
    files: [{ path: "unicode.txt", text: "é 😀 TODO" }] });
  // Act.
  await page.locator(".diagnostic-location").click();
  // Assert.
  assert.equal(await page.locator("#source").evaluate(input =>
    input.value.slice(input.selectionStart, input.selectionEnd)), "TODO");
});

test("switch_example_dirty_workspace_requires_deliberate_replacement", async t => {
  // Arrange.
  const page = await openPage(t);
  await page.locator("#context-file").selectOption("0");
  await page.locator("#source").fill("unsaved edits");
  await page.locator("#example").selectOption("config");
  // Act.
  await page.locator("#load-example").click();
  await page.locator("#cancel-example").click();
  // Assert.
  assert.equal(await page.locator("#source").inputValue(), "unsaved edits");
});

test("load_configuration_example_runs_cross_source_join", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await page.locator("#example").selectOption("config");
  await page.locator("#load-example").click();
  await page.locator("#output").getByText("MISSING_DEVELOPMENT_CONFIG", { exact: true }).waitFor();
  // Assert.
  assert.equal(await page.locator(".diagnostic").count(), 1);
});

test("export_edited_workspace_download_is_importable", async t => {
  // Arrange.
  const page = await openPage(t);
  await page.locator("#context-file").selectOption("0");
  await page.locator("#source").fill("Saved é 😀");
  // Act.
  const download = page.waitForEvent("download");
  await page.locator("#export").click();
  const path = await (await download).path();
  const workspace = await importWorkspace(await readFile(path));
  // Assert.
  assert.equal(workspace.files[0].text, "Saved é 😀");
});

test("resize_keyboard_split_updates_editor_geometry", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await page.locator("#editor-divider").press("ArrowRight");
  // Assert.
  assert.equal(await page.locator("#editor-divider").getAttribute("aria-valuenow"), "55");
});

test("expand_results_navigation_restores_editors", async t => {
  // Arrange.
  const page = await openPage(t);
  await page.locator("#expand-results").click();
  // Act.
  await page.locator(".diagnostic-location").first().click();
  // Assert.
  assert.deepEqual([await page.locator("#editors").isVisible(),
    await page.locator("#expand-results").getAttribute("aria-pressed")], [true, "false"]);
});

test("copy_results_writes_complete_json_to_browser_clipboard", async t => {
  // Arrange.
  const page = await openPage(t);
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  // Act.
  await page.locator("#copy-results").click();
  await page.waitForFunction(() => document.getElementById("status").textContent.startsWith("Full engine response"));
  const response = JSON.parse(await page.evaluate(() => navigator.clipboard.readText()));
  // Assert.
  assert.equal(response.result.length, 3);
});

test("escape_editor_allows_keyboard_focus_to_leave", async t => {
  // Arrange.
  const page = await openPage(t);
  await page.locator("#context-file").selectOption("0");
  await page.locator("#source").focus();
  // Act.
  await page.locator("#source").press("Escape");
  // Assert.
  assert.equal(await page.locator("#source").evaluate(input => document.activeElement === input), false);
});

test("render_markup_in_diagnostic_never_creates_html", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await importProject(page, {
    definition: 'source txt from "*.txt" { warn A forbid "a" message "<img src=x onerror=alert(1)>" }',
    files: [{ path: "a.txt", text: "a" }],
  });
  // Assert.
  assert.deepEqual([await page.locator("#output img").count(),
    await page.locator(".diagnostic-message").innerText()], [0, "<img src=x onerror=alert(1)>"]);
});

for (const width of [390, 768, 1280, 1440]) {
  test(`layout_${width}_pixels_stays_within_viewport`, async t => {
    // Arrange.
    const page = await openPage(t, { width, height: 1000 });
    // Act.
    const sizes = await page.evaluate(() => [document.documentElement.scrollWidth, window.innerWidth]);
    if (process.env.RSPOT_SCREENSHOTS) {
      await mkdir(process.env.RSPOT_SCREENSHOTS, { recursive: true });
      await page.screenshot({ path: `${process.env.RSPOT_SCREENSHOTS}/workbench-${width}.png`,
        fullPage: true, animations: "disabled" });
    }
    // Assert.
    assert.equal(sizes[0], sizes[1]);
  });
}

test("switch_file_tabs_preserves_rule_and_source_edits", async t => {
  // Arrange.
  const page = await openPage(t);
  await page.locator("#auto-run").uncheck();
  const definition = await page.locator("#definition").inputValue();
  await page.locator("#definition").fill(`${definition}\n// keep my edit`);
  // Act.
  await page.locator("#source-tabs button").first().click();
  await page.locator("#source").fill("source edits");
  await page.locator("#definition-tab").click();
  // Assert.
  assert.deepEqual([await page.locator("#definition").inputValue(), await page.locator("#source").inputValue()],
    [`${definition}\n// keep my edit`, "source edits"]);
});

test("select_fact_node_displays_typed_fields_in_inspector", async t => {
  // Arrange.
  const page = await openPage(t);
  await page.locator('[data-operation="inspect"]').click();
  // Act.
  await page.locator(".fact-node").nth(1).click();
  // Assert.
  assert.match(await page.locator(".fact-inspector").innerText(), /has_tag \(boolean\)\s+false/);
});

test("navigate_fact_inspector_opens_source_and_selects_record", async t => {
  // Arrange.
  const page = await openPage(t);
  await page.locator('[data-operation="inspect"]').click();
  await page.locator(".fact-node").nth(1).click();
  // Act.
  await page.locator(".fact-inspector .jump").click();
  // Assert.
  assert.equal(await page.locator("#source").evaluate(input =>
    input.value.slice(input.selectionStart, input.selectionEnd)), 'POST "/users".WithGroupName("v1")');
});

test("switch_facts_to_json_preserves_complete_fields", async t => {
  // Arrange.
  const page = await openPage(t);
  await page.locator('[data-operation="inspect"]').click();
  await page.locator(".fact-node").first().waitFor();
  // Act.
  await page.locator("#view-raw").click();
  const records = JSON.parse(await page.locator(".json-output").innerText());
  // Assert.
  assert.deepEqual(records.map(record => [record.name, record.fields.has_tag]),
    [["Route", true], ["Route", false], ["Route", true]]);
});

test("switch_json_to_tokens_restores_token_table", async t => {
  // Arrange.
  const page = await openPage(t);
  await page.locator('[data-operation="inspect"]').click();
  await page.locator(".fact-node").first().waitFor();
  await page.locator("#view-raw").click();
  // Act.
  await page.locator('[data-operation="tokenize"]').click();
  await page.locator(".result-table").waitFor();
  // Assert.
  assert.equal(await page.locator("#representation").isVisible(), false);
});

test("overview_metrics_show_actual_workspace_and_target_counts", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await page.waitForFunction(() => document.getElementById("metric-test-count").textContent === "3 / 3");
  // Assert.
  assert.deepEqual(await page.locator(".metric strong").allTextContents().then(values => values.slice(1)),
    ["3 / 3", "3", "31"]);
});

test("rename_source_file_updates_workspace_without_losing_contents", async t => {
  // Arrange.
  const page = await openPage(t);
  await page.locator("#context-file").selectOption("0");
  const source = await page.locator("#source").inputValue();
  // Act.
  await page.locator("#rename-file").click();
  await page.locator("#rename-path").fill("routes/people.api");
  await page.locator("#rename-form").getByRole("button", { name: "Rename file", exact: true }).click();
  // Assert.
  assert.deepEqual([await page.locator("#editor-breadcrumb").innerText(),
    await page.locator("#source").inputValue()], ["routes/people.api", source]);
});

test("toggle_theme_preserves_active_editor_contents", async t => {
  // Arrange.
  const page = await openPage(t);
  const definition = await page.locator("#definition").inputValue();
  // Act.
  await page.locator("#theme").click();
  // Assert.
  assert.deepEqual([await page.locator("body").getAttribute("data-theme"),
    await page.locator("#definition").inputValue()], ["dark", definition]);
});

test("collapse_source_folder_hides_its_files", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await page.getByRole("button", { name: "Toggle folder routes", exact: true }).click();
  // Assert.
  assert.equal(await page.locator('#file-tree button[title="routes/users.api"]').isVisible(), false);
});

test("render_long_input_path_stays_single_line_with_full_tooltip", async t => {
  // Arrange.
  const folder = "services/authentication/internal/very/deeply/nested/folder";
  const path = `${folder}/extremely_long_source_file_name_for_truncation_check.txt`;
  const page = await openPage(t);
  // Act.
  await importProject(page, { definition: 'source txt from "**/*.txt" {}', files: [{ path, text: "a" }] });
  const metrics = await page.evaluate(fullPath => {
    const toggle = document.querySelector("#file-tree .folder-label");
    const file = document.querySelector(`#file-tree button[title="${fullPath}"]`);
    const folderText = toggle.querySelector(".file-path");
    const fileText = file.querySelector(".file-path");
    return {
      folderTitle: toggle.title,
      fileTitle: file.title,
      folderHeight: toggle.getBoundingClientRect().height,
      folderLine: getComputedStyle(folderText).whiteSpace,
      folderOverflow: getComputedStyle(folderText).textOverflow,
      fileHeight: file.getBoundingClientRect().height,
      fileLine: getComputedStyle(fileText).whiteSpace,
      fileOverflow: getComputedStyle(fileText).textOverflow,
    };
  }, path);
  // Assert.
  assert.deepEqual(
    [metrics.folderTitle, metrics.fileTitle, metrics.folderLine, metrics.folderOverflow,
      metrics.fileLine, metrics.fileOverflow],
    [folder, path, "nowrap", "ellipsis", "nowrap", "ellipsis"],
  );
  assert.ok(metrics.folderHeight < 40 && metrics.fileHeight < 40);
});

test("scroll_file_tree_many_files_stays_above_add_file_form", async t => {
  // Arrange.
  const files = Array.from({ length: 30 }, (_, index) => ({ path: `dir_${index}/file_${index}.txt`, text: "a" }));
  const page = await openPage(t, { width: 1440, height: 900 });
  await importProject(page, { definition: 'source txt from "**/*.txt" {}', files });
  // Act.
  await page.locator("#new-file").click();
  const layout = await page.evaluate(() => {
    const tree = document.getElementById("file-tree");
    const form = document.getElementById("add-file");
    return {
      overflowY: getComputedStyle(tree).overflowY,
      scrolls: tree.scrollHeight > tree.clientHeight,
      treeBottom: tree.getBoundingClientRect().bottom,
      formTop: form.getBoundingClientRect().top,
    };
  });
  // Assert.
  assert.ok(layout.overflowY === "auto" && layout.scrolls && layout.treeBottom <= layout.formTop + 0.5);
});

test("select_long_input_file_keeps_rename_and_delete_on_one_line", async t => {
  // Arrange.
  const path = "services/authentication/internal/very/deeply/nested/folder/extremely_long_filename_here.txt";
  const page = await openPage(t, { width: 1024, height: 900 });
  // Act.
  await importProject(page, { definition: 'source txt from "**/*.txt" {}', files: [{ path, text: "a" }] });
  await page.locator("#source-tabs button").first().click();
  const toolbar = await page.evaluate(() => {
    const breadcrumb = document.getElementById("editor-breadcrumb");
    const rename = document.getElementById("rename-file").getBoundingClientRect();
    const remove = document.getElementById("remove").getBoundingClientRect();
    return {
      title: breadcrumb.title,
      truncated: breadcrumb.scrollWidth > breadcrumb.clientWidth,
      sameRow: Math.abs(rename.top - remove.top) < 1,
      nonOverlapping: rename.right <= remove.left + 0.5,
    };
  });
  // Assert.
  assert.deepEqual([toolbar.title, toolbar.truncated, toolbar.sameRow, toolbar.nonOverlapping],
    [path, true, true, true]);
});

test("close_and_reopen_source_tab_preserves_workspace_file", async t => {
  // Arrange.
  const page = await openPage(t);
  await page.locator('#source-tabs button[title="routes/users.api"]').click();
  // Act.
  await page.getByRole("button", { name: "Close routes/users.api", exact: true }).click();
  const closed = await page.locator('#source-tabs button[title="routes/users.api"]').count();
  await page.locator('#file-tree button[title="routes/users.api"]').click();
  // Assert.
  assert.deepEqual([closed, await page.locator('#source-tabs button[title="routes/users.api"]').count(),
    await page.locator("#editor-breadcrumb").innerText()], [0, 1, "routes/users.api"]);
});

test("scroll_editor_tabs_many_files_shows_scrollbar_and_scrolls_horizontally", async t => {
  // Arrange.
  const files = Array.from({ length: 20 }, (_, index) => ({ path: `module_${index}/source_file_${index}.txt`,
    text: "a" }));
  const page = await openPage(t, { width: 1280, height: 900 });
  await importProject(page, { definition: 'source txt from "**/*.txt" {}', files });
  // Act.
  const state = await page.evaluate(() => {
    const tabs = document.getElementById("editor-tabs");
    tabs.dispatchEvent(new WheelEvent("wheel", { deltaY: 200, cancelable: true }));
    return {
      overflowX: getComputedStyle(tabs).overflowX,
      scrollbarWidth: getComputedStyle(tabs).scrollbarWidth,
      scrolls: tabs.scrollWidth > tabs.clientWidth,
      scrollLeft: tabs.scrollLeft,
    };
  });
  // Assert.
  assert.ok(state.overflowX === "auto" && state.scrollbarWidth !== "none" && state.scrolls && state.scrollLeft > 0);
});

test("render_long_diagnostic_path_stays_within_card_bounds", async t => {
  // Arrange.
  const path = "services/authentication/internal/very/deeply/nested/extremely_long_filename_with_violation.txt";
  const page = await openPage(t, { width: 1280, height: 900 });
  // Act.
  await importProject(page, {
    definition: 'source txt from "**/*.txt" { warn TODO forbid "TODO" message "Remove TODO" }',
    files: [{ path, text: "TODO\n" }],
  });
  const fits = await page.evaluate(() => {
    const card = document.querySelector(".diagnostic").getBoundingClientRect();
    const location = document.querySelector(".diagnostic-location").getBoundingClientRect();
    return location.right <= card.right + 0.5;
  });
  // Assert.
  assert.equal(fits, true);
});

test("rename_source_duplicate_path_keeps_original_workspace", async t => {
  // Arrange.
  const page = await openPage(t);
  await page.locator("#context-file").selectOption("0");
  // Act.
  await page.locator("#rename-file").click();
  await page.locator("#rename-path").fill("routes/orders.api");
  await page.locator("#rename-form").getByRole("button", { name: "Rename file", exact: true }).click();
  // Assert.
  assert.deepEqual([await page.locator("#rename-error").innerText(),
    await page.locator("#editor-breadcrumb").innerText()],
  ["File already exists: routes/orders.api", "routes/users.api"]);
});

test("delete_last_source_file_disables_rename_action", async t => {
  // Arrange.
  const page = await openPage(t);
  await page.locator("#context-file").selectOption("0");
  await page.locator("#remove").click();
  await page.locator("#remove").click();
  // Act.
  await page.locator("#remove").click();
  // Assert.
  assert.equal(await page.locator("#rename-file").isDisabled(), true);
});

test("open_playground_prepares_parse_and_facts_before_tab_selection", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await page.waitForFunction(() => document.getElementById("parse-count").textContent === "1"
    && document.getElementById("fact-count").textContent === "3");
  // Assert.
  assert.deepEqual([await page.locator("#parse-count").innerText(), await page.locator("#fact-count").innerText(),
    await page.locator('[data-operation="analyze"]').getAttribute("aria-pressed")], ["1", "3", "true"]);
});

test("open_prepared_tabs_reuses_results_without_worker_requests", async t => {
  // Arrange.
  const page = await openPage(t);
  await page.waitForFunction(() => document.getElementById("parse-count").textContent === "1"
    && document.getElementById("fact-count").textContent === "3");
  await page.evaluate(() => {
    window.recordedOperations = [];
    const original = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function(message, ...args) {
      if (message.operation) window.recordedOperations.push(message.operation);
      return original.call(this, message, ...args);
    };
  });
  // Act.
  await page.locator('[data-operation="parse"]').click();
  await page.locator(".match-tree").waitFor();
  await page.locator('[data-operation="inspect"]').click();
  await page.locator(".fact-node").first().waitFor();
  // Assert.
  assert.deepEqual(await page.evaluate(() => window.recordedOperations), []);
});

for (const width of [390, 1440, 1920]) {
  test(`open_editor_${width}_pixels_uses_preferred_font_and_18px_line_height`, async t => {
    // Arrange.
    const page = await openPage(t, { width, height: 1000 });
    // Act.
    const styles = await page.locator("#definition, #definition-highlight, #definition-lines").evaluateAll(nodes =>
      nodes.map(node => ({ font: getComputedStyle(node).fontFamily.split(",")[0].replaceAll('"', ""),
        lineHeight: getComputedStyle(node).lineHeight })));
    // Assert.
    assert.deepEqual(styles, Array(3).fill({ font: "Liga Comic Mono", lineHeight: "18px" }));
  });
}

test("badge_values_one_to_three_digits_keep_width_and_center_alignment", async t => {
  // Arrange.
  const page = await openPage(t);
  await page.waitForFunction(() => document.getElementById("test-count").textContent === "3");
  // Act.
  const measurements = await page.locator("#views button > span").evaluateAll(badges => badges.map(badge => {
    const sizes = ["1", "12", "123"].map(value => {
      badge.textContent = value;
      const bounds = badge.getBoundingClientRect();
      const range = document.createRange();
      range.selectNodeContents(badge);
      const text = range.getBoundingClientRect();
      return { width: bounds.width, offset: Math.abs(text.x + text.width / 2 - bounds.x - bounds.width / 2) };
    });
    return sizes.every(size => Math.abs(size.width - sizes[0].width) < 0.1 && size.offset < 0.6);
  }));
  // Assert.
  assert.deepEqual(measurements, [true, true, true, true, true]);
});

test("create_definition_file_links_entry_and_analyzes_new_rules", async t => {
  // Arrange.
  const page = await openPage(t);
  await importProject(page, { definition: 'source base from "*.txt" { info BASE forbid "x" message "base" }',
    files: [{ path: "a.txt", text: "a" }] });
  // Act.
  await page.locator("#new-definition").click();
  await page.locator("#path").fill("checks/new.rspot");
  await page.locator('#add-file button[type="submit"]').click();
  await page.locator("#definition").fill('source other from "*.txt" { warn NEW forbid "a" message "new rule" }');
  await page.locator(".rule-id").getByText("NEW", { exact: true }).waitFor();
  await page.locator("#definition-tab").click();
  // Assert.
  assert.ok((await page.locator("#definition").inputValue()).startsWith('import "checks/new.rspot"\n'));
});

test("load_modular_example_combines_definitions_and_tests", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await page.locator("#example").selectOption("modular");
  await page.locator("#load-example").click();
  await page.waitForFunction(() => document.getElementById("definition-count").textContent === "3"
    && document.getElementById("metric-test-count").textContent === "3 / 3");
  // Assert.
  assert.deepEqual([await page.locator("#additional-definitions button").count(),
    await page.locator(".diagnostic").count()], [2, 3]);
});

test("navigate_imported_definition_error_opens_correct_file_and_span", async t => {
  // Arrange.
  const page = await openPage(t);
  await page.locator("#archive").setInputFiles({ name: "project.zip", mimeType: "application/zip",
    buffer: Buffer.from(exportWorkspace({ definition: 'import "checks/bad.rspot"',
      definitions: [{ path: "checks/bad.rspot", text: "@" }], files: [{ path: "a.txt", text: "a" }] })) });
  // Act.
  await page.getByRole("button", { name: "checks/bad.rspot:0..1", exact: true }).click();
  // Assert.
  assert.deepEqual([await page.locator("#editor-breadcrumb").innerText(),
    await page.locator("#definition").evaluate(input => input.value.slice(input.selectionStart, input.selectionEnd))],
  ["checks/bad.rspot", "@"]);
});

test("export_workspace_preserves_multiple_rule_file_edits", async t => {
  // Arrange.
  const page = await openPage(t);
  await page.locator("#example").selectOption("modular");
  await page.locator("#load-example").click();
  await page.locator('#definition-tabs button[title="rules/routes.rspot"]').click();
  const text = `${await page.locator("#definition").inputValue()}\n// retained edit`;
  await page.locator("#definition").fill(text);
  // Act.
  const downloaded = page.waitForEvent("download");
  await page.locator("#export").click();
  const path = await (await downloaded).path();
  const restored = await importWorkspace(await readFile(path));
  // Assert.
  assert.equal(restored.definitions.find(file => file.path === "rules/routes.rspot").text, text);
});

test("import_rule_files_multiple_selection_combines_rules", async t => {
  // Arrange.
  const page = await openPage(t);
  await importProject(page, { definition: 'source base from "*.txt" { info BASE forbid "x" message "base" }',
    files: [{ path: "a.txt", text: "a" }] });
  // Act.
  await page.locator("#definition-upload").setInputFiles([
    { name: "first.rspot", mimeType: "text/plain",
      buffer: Buffer.from('source first from "*.txt" { warn FIRST forbid "a" message "first" }') },
    { name: "second.rspot", mimeType: "text/plain",
      buffer: Buffer.from('source second from "*.txt" { warn SECOND forbid "a" message "second" }') },
  ]);
  await page.waitForFunction(() => document.getElementById("diagnostic-count").textContent === "2");
  // Assert.
  assert.deepEqual((await page.locator(".rule-id").allTextContents()).sort(), ["FIRST", "SECOND"]);
});

test("import_rule_files_duplicate_names_leaves_workspace_unchanged", async t => {
  // Arrange.
  const page = await openPage(t);
  const definition = await page.locator("#definition").inputValue();
  const buffer = Buffer.from('source extra from "*.txt" { warn A forbid "a" message "a" }');
  // Act.
  await page.locator("#definition-upload").setInputFiles([
    { name: "same.rspot", mimeType: "text/plain", buffer },
    { name: "same.rspot", mimeType: "text/plain", buffer },
  ]);
  await page.waitForFunction(() => document.getElementById("status").textContent.startsWith("Duplicate selected"));
  // Assert.
  assert.deepEqual([await page.locator("#definition-count").innerText(),
    await page.locator("#definition").inputValue()], ["1", definition]);
});

test("edit_source_tokens_active_auto_run_updates_workspace_findings", async t => {
  // Arrange.
  const page = await openPage(t);
  await page.locator('[data-operation="tokenize"]').click();
  await page.locator("#context-file").selectOption("0");
  // Act.
  await page.locator("#source").fill("");
  await page.waitForFunction(() => document.getElementById("diagnostic-count").textContent === "1"
    && document.getElementById("fact-count").textContent === "0");
  // Assert.
  assert.deepEqual(await page.locator("#metric-finding-count, #parse-count, #fact-count").allTextContents(),
    ["1", "0", "0"]);
});

test("hover_result_tab_keeps_centered_badge_border_visible", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await page.locator('[data-operation="analyze"]').hover();
  const badge = await page.locator("#diagnostic-count").evaluate(node => {
    const style = getComputedStyle(node);
    const bounds = node.getBoundingClientRect();
    const range = document.createRange();
    range.selectNodeContents(node);
    const text = range.getBoundingClientRect();
    return { border: style.borderTopWidth, align: style.alignItems,
      offset: text.y + text.height / 2 - bounds.y - bounds.height / 2 };
  });
  // Assert.
  assert.ok(badge.border === "1px" && badge.align === "center" && Math.abs(badge.offset - 1) < 0.6);
});

test("example_picker_has_space_between_dropdown_and_load", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  const gap = await page.evaluate(() => document.getElementById("load-example").getBoundingClientRect().left
    - document.getElementById("example").getBoundingClientRect().right);
  // Assert.
  assert.ok(gap >= 6);
});

test("open_playground_favicon_matches_loaded_header_icon", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  const icon = await page.locator(".brand-mark img").evaluate(node => ({
    source: node.getAttribute("src"), favicon: document.querySelector('link[rel="icon"]').getAttribute("href"),
    loaded: node.complete && node.naturalWidth > 0,
  }));
  // Assert.
  assert.ok(icon.loaded && icon.source === icon.favicon);
});

test("scroll_editor_moves_highlight_and_gutter_with_native_input", async t => {
  // Arrange.
  const page = await openPage(t);
  await page.locator("#auto-run").uncheck();
  await page.locator("#context-file").selectOption("0");
  await page.locator("#source").fill(Array.from({ length: 150 }, (_, i) => `row_${i} ${"x".repeat(200)}`).join("\n"));
  // Act.
  const offsets = await page.locator("#source").evaluate(input => {
    input.scrollTop = 297;
    input.scrollLeft = 51;
    input.dispatchEvent(new Event("scroll"));
    const paint = new DOMMatrix(getComputedStyle(document.getElementById("source-highlight")).transform);
    const gutter = new DOMMatrix(getComputedStyle(document.getElementById("source-lines")).transform);
    return [paint.m41 + input.scrollLeft, paint.m42 + input.scrollTop, gutter.m42 + input.scrollTop];
  });
  // Assert.
  assert.ok(offsets.every(offset => Math.abs(offset) < 0.1));
});

for (const trailing of [false, true]) {
  test(`scroll_editor_${trailing ? "trailing_newline" : "last_text_line"}_keeps_last_row_visible`, async t => {
    // Arrange.
    const page = await openPage(t);
    await page.locator("#auto-run").uncheck();
    await page.locator("#context-file").selectOption("0");
    const value = Array.from({ length: 150 }, (_, i) => `row_${i} ${"x".repeat(200)}`).join("\n");
    await page.locator("#source").fill(value + (trailing ? "\n" : ""));
    // Act.
    await page.locator("#source").press("Control+End");
    const visible = await page.locator("#source").evaluate(input => {
      input.scrollTop = input.scrollHeight;
      input.dispatchEvent(new Event("scroll"));
      const bounds = input.getBoundingClientRect();
      const row = document.getElementById("source-lines").lastElementChild.getBoundingClientRect();
      return row.top >= bounds.top && row.bottom <= bounds.top + input.clientHeight;
    });
    // Assert.
    assert.equal(visible, true);
  });
}
