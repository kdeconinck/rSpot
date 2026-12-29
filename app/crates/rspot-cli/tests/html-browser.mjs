// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Offline Chromium checks against dashboards produced by the real CLI; Playwright is optional test tooling. */
import assert from "node:assert/strict";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { spawnSync } from "node:child_process";
import { pathToFileURL } from "node:url";
import { after, test } from "node:test";

const provider = process.argv[2] ? pathToFileURL(resolve(process.argv[2])).href : "playwright";
const { chromium } = await import(provider);
const browser = await chromium.launch({ headless: true });
const folder = await mkdtemp(join(tmpdir(), "rspot-dashboard-"));
const cli = resolve("app/target/release/rspot");
const policy = resolve("examples/no-todo/rules.rspot");
const source = resolve("examples/no-todo/sample");
const invoke = (format, flags = []) => spawnSync(cli,
  ["analyze", policy, source, "--format", format, ...flags, "--no-cache"], { encoding: "utf8" });
const html = invoke("html");
assert.equal(html.status, 1, html.stderr);
await writeFile(join(folder, "index.html"), html.stdout);
const snippetHtml = invoke("html", ["--show-snippets"]);
assert.equal(snippetHtml.status, 1, snippetHtml.stderr);
await writeFile(join(folder, "snippets.html"), snippetHtml.stdout);
const snippetSarif = JSON.parse(invoke("sarif", ["--show-snippets"]).stdout);
const clean = spawnSync(cli, ["analyze", policy, folder, "--format", "html", "--no-cache"], { encoding: "utf8" });
assert.equal(clean.status, 0, clean.stderr);
await writeFile(join(folder, "clean.html"), clean.stdout);
const initialSarif = JSON.parse(invoke("sarif").stdout);
after(async () => { await browser.close(); await rm(folder, { recursive: true, force: true }); });

async function openPage(t, viewport = { width: 1440, height: 1000 }) {
  const context = await browser.newContext({ viewport, offline: true, acceptDownloads: true });
  t.after(() => context.close());
  const page = await context.newPage();
  const errors = [];
  const requests = [];
  page.on("pageerror", error => errors.push(error.message));
  page.on("request", request => { if (/^https?:/.test(request.url())) requests.push(request.url()); });
  t.after(() => assert.deepEqual({ errors, requests }, { errors: [], requests: [] }));
  await page.goto(pathToFileURL(join(folder, "index.html")).href);
  await page.locator(".finding").first().waitFor();
  return page;
}

function sarifFile(sarif, name = "import.sarif") {
  return { name, mimeType: "application/json", buffer: Buffer.from(JSON.stringify(sarif)) };
}

function report(messages, tool = "Other scanner") {
  return { version: "2.1.0", runs: [{ tool: { driver: { name: tool } }, results: messages.map(message =>
    ({ ruleId: "EXAMPLE", level: "warning", message: { text: message } })) }] };
}

test("open_file_offline_renders_real_cli_findings", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  const counts = await page.locator(".metric strong").allTextContents();
  // Assert.
  assert.deepEqual([counts, await page.locator(".finding-meta").first().isVisible()], [["1", "2", "0", "2"], true]);
});

test("open_clean_report_displays_empty_state", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await page.goto(pathToFileURL(join(folder, "clean.html")).href);
  await page.locator(".empty").waitFor();
  // Assert.
  assert.deepEqual([await page.locator(".metric strong").allTextContents(),
    await page.locator(".empty").textContent()],
  [["0", "0", "0", "0"], "All clear. No findings in this report collection."]);
});

test("open_snippet_report_displays_numbered_context_and_highlight", async t => {
  // Arrange.
  const page = await openPage(t);
  await page.goto(pathToFileURL(join(folder, "snippets.html")).href);
  // Act.
  await page.locator(".finding summary").first().click();
  // Assert.
  assert.deepEqual([await page.locator(".source-snippet").first().locator(".snippet-number").allTextContents(),
    await page.locator(".source-snippet").first().locator("mark").allTextContents()], [["3", "4"], ["FIXME"]]);
});

test("open_report_without_embedded_source_keeps_location_without_preview", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await page.locator(".finding summary").first().click();
  // Assert.
  assert.equal(await page.locator(".source-snippet").count(), 0);
});

test("open_dashboard_default_groups_by_diagnostic", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  const group = await page.locator("#group").inputValue();
  // Assert.
  assert.deepEqual([group, await page.locator(".finding-group").count(), await page.locator(".finding").count()],
    ["diagnostic", 2, 3]);
});

test("toggle_finding_group_collapses_and_expands_findings", async t => {
  // Arrange.
  const page = await openPage(t);
  const group = page.locator(".finding-group").first();
  const card = group.locator(".finding").first();
  // Act.
  await group.locator(".group-heading").click();
  const collapsedVisible = await card.isVisible();
  await group.locator(".group-heading").click();
  const expandedVisible = await card.isVisible();
  // Assert.
  assert.deepEqual([collapsedVisible, expandedVisible], [false, true]);
});

test("group_diagnostic_collects_findings_under_rule_headings", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await page.locator("#group").selectOption("diagnostic");
  const groups = await page.locator(".finding-group").evaluateAll(nodes => nodes.map(node =>
    [node.querySelector("h3").textContent, node.querySelectorAll(".finding").length]));
  // Assert.
  assert.deepEqual(groups, [["NO_FIXME · rSpot", 1], ["NO_TODO · rSpot", 2]]);
});

test("group_file_collects_different_rules_under_path_headings", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await page.locator("#group").selectOption("file");
  const groups = await page.locator(".finding-group").evaluateAll(nodes => nodes.map(node =>
    [node.querySelector("h3").textContent, node.querySelectorAll(".finding").length]));
  // Assert.
  assert.deepEqual(groups, [["nested/checklist.txt", 1], ["notes.txt", 2]]);
});

test("import_duplicate_report_merges_findings_and_retains_provenance", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await page.locator("#sarif-files").setInputFiles(sarifFile(initialSarif));
  await page.locator("#status").filter({ hasText: "Imported 1 report" }).waitFor();
  await page.locator(".finding summary").first().click();
  // Assert.
  assert.deepEqual([await page.locator(".finding").count(), await page.locator(".provenance").first().textContent()],
    [3, "Reported in: rSpot analysis · import.sarif"]);
});

test("import_source_report_enriches_existing_findings_without_duplicates", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await page.locator("#sarif-files").setInputFiles(sarifFile(snippetSarif));
  await page.locator("#status").filter({ hasText: "Imported 1 report" }).waitFor();
  await page.locator(".finding summary").first().click();
  // Assert.
  assert.deepEqual([await page.locator(".finding").count(),
    await page.locator(".source-snippet").first().locator("mark").textContent()], [3, "FIXME"]);
});

test("import_multiple_reports_merges_all_runs", async t => {
  // Arrange.
  const page = await openPage(t);
  const combined = report(["One"]);
  combined.runs.push(...report(["Two"], "Third scanner").runs);
  // Act.
  await page.locator("#sarif-files").setInputFiles([
    sarifFile(combined, "one.sarif"), sarifFile(report(["Three"]), "two.sarif"),
  ]);
  await page.locator("#status").filter({ hasText: "Imported 2 report" }).waitFor();
  // Assert.
  assert.equal(await page.locator(".finding").count(), 6);
});

test("import_invalid_batch_preserves_existing_reports", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await page.locator("#sarif-files").setInputFiles([sarifFile(report(["Valid"])),
    { name: "broken.sarif", mimeType: "application/json", buffer: Buffer.from("not JSON") }]);
  await page.locator("#status").filter({ hasText: "Import failed" }).waitFor();
  // Assert.
  assert.deepEqual([await page.locator(".finding").count(), await page.locator("#reports li").count()], [3, 1]);
});

test("filter_severity_and_query_resets_to_all_findings", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await page.locator('#level-filters input[value="error"]').check();
  const errorCount = await page.locator(".finding").count();
  await page.locator('#level-filters input[value="warning"]').check();
  const combinedCount = await page.locator(".finding").count();
  await page.locator("#query").fill("missing text");
  const empty = await page.locator(".empty").textContent();
  await page.locator("#clear").click();
  // Assert.
  assert.deepEqual([errorCount, combinedCount, empty, await page.locator(".finding").count()],
    [1, 3, "No findings match these filters.", 3]);
});

test("filter_grouped_findings_updates_counts_and_keeps_grouping", async t => {
  // Arrange.
  const page = await openPage(t);
  await page.locator("#group").selectOption("diagnostic");
  // Act.
  await page.locator('#level-filters input[value="warning"]').check();
  const filtered = await page.locator(".finding-group").evaluateAll(nodes => nodes.map(node =>
    [node.querySelector("h3").textContent, node.querySelector(".group-heading > span").textContent]));
  await page.locator("#clear").click();
  // Assert.
  assert.deepEqual([filtered, await page.locator("#group").inputValue(),
    await page.locator(".finding-group").count()], [[["NO_TODO · rSpot", "2 findings"]], "diagnostic", 2]);
});

test("import_grouped_report_retains_findings_without_locations", async t => {
  // Arrange.
  const page = await openPage(t);
  await page.locator("#group").selectOption("file");
  // Act.
  await page.locator("#sarif-files").setInputFiles(sarifFile(report(["Project finding"])));
  await page.locator("#status").filter({ hasText: "Imported 1 report" }).waitFor();
  // Assert.
  assert.equal(await page.locator('.finding-group[aria-label="No physical location"] .finding').count(), 1);
});

test("save_hostile_import_reopens_merged_dashboard_without_execution", async t => {
  // Arrange.
  const page = await openPage(t);
  const hostile = '</script><img src=x onerror="window.compromised=true"> & {{style}}';
  await page.locator("#sarif-files").setInputFiles(sarifFile(report([hostile])));
  await page.locator("#status").filter({ hasText: "Imported 1 report" }).waitFor();
  // Act.
  const download = page.waitForEvent("download");
  await page.locator("#save").click();
  const saved = join(folder, "merged.html");
  await (await download).saveAs(saved);
  await page.goto(pathToFileURL(saved).href);
  await page.locator(".finding").first().waitFor();
  // Assert.
  assert.deepEqual([await page.locator(".finding").count(), await page.locator("img").count(),
    await page.evaluate(() => Boolean(window.compromised)),
    (await page.locator(".finding-message").allTextContents()).includes(hostile)], [4, 0, false, true]);
});

test("save_imported_source_reopens_literal_snippet_without_executable_markup", async t => {
  // Arrange.
  const page = await openPage(t);
  const hostile = '</script><img src=x onerror="window.compromised=true">';
  const sarif = report(["Suspicious code"]);
  sarif.runs[0].results[0].locations = [{ physicalLocation: { region:
    { startLine: 12, startColumn: 7, snippet: { text: hostile } } } }];
  await page.locator("#sarif-files").setInputFiles(sarifFile(sarif));
  await page.locator("#status").filter({ hasText: "Imported 1 report" }).waitFor();
  // Act.
  const download = page.waitForEvent("download");
  await page.locator("#save").click();
  const saved = join(folder, "saved-source.html");
  await (await download).saveAs(saved);
  await page.goto(pathToFileURL(saved).href);
  const finding = page.locator(".finding").filter({ hasText: "Suspicious code" });
  await finding.locator("summary").click();
  // Assert.
  assert.deepEqual([await finding.locator(".snippet-number").textContent(),
    await finding.locator(".source-snippet mark").textContent(), await page.locator("img").count()],
  ["12", hostile, 0]);
});

test("paginate_large_import_limits_visible_results", async t => {
  // Arrange.
  const page = await openPage(t);
  const messages = Array.from({ length: 120 }, (_, index) => `Finding ${index}`);
  await page.locator("#sarif-files").setInputFiles(sarifFile(report(messages)));
  await page.locator("#status").filter({ hasText: "Imported 1 report" }).waitFor();
  // Act.
  await page.locator("#next").click();
  // Assert.
  assert.deepEqual([await page.locator(".finding").count(), await page.locator("#page").textContent()],
    [50, "Page 2 of 3"]);
});

test("paginate_grouped_import_continues_large_groups_without_losing_findings", async t => {
  // Arrange.
  const page = await openPage(t);
  const messages = Array.from({ length: 120 }, (_, index) => `Finding ${index}`);
  await page.locator("#sarif-files").setInputFiles(sarifFile(report(messages)));
  await page.locator("#status").filter({ hasText: "Imported 1 report" }).waitFor();
  await page.locator("#group").selectOption("diagnostic");
  // Act.
  await page.locator("#next").click();
  await page.locator("#next").click();
  const groups = await page.locator(".finding-group").evaluateAll(nodes => nodes.map(node =>
    [node.querySelector("h3").textContent, node.querySelectorAll(".finding").length]));
  // Assert.
  assert.deepEqual(groups, [["EXAMPLE · Other scanner", 20], ["NO_FIXME · rSpot", 1], ["NO_TODO · rSpot", 2]]);
});

test("open_mobile_dashboard_fits_viewport", async t => {
  // Arrange.
  const page = await openPage(t, { width: 375, height: 812 });
  // Act.
  const fits = await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth);
  // Assert.
  assert.equal(fits, true);
});

test("open_mobile_source_preview_scrolls_long_lines_inside_dashboard", async t => {
  // Arrange.
  const page = await openPage(t, { width: 375, height: 812 });
  const sarif = report(["Long source"]);
  sarif.runs[0].results[0].locations = [{ physicalLocation: {
    region: { startLine: 1, startColumn: 201, endColumn: 205 },
    contextRegion: { startLine: 1, snippet: { text: `${"x".repeat(200)}TODO` } },
  } }];
  await page.locator("#sarif-files").setInputFiles(sarifFile(sarif));
  await page.locator("#status").filter({ hasText: "Imported 1 report" }).waitFor();
  // Act.
  const finding = page.locator(".finding").filter({ hasText: "Long source" });
  await finding.locator("summary").click();
  const layout = await finding.locator(".source-snippet").evaluate(node =>
    [node.scrollWidth > node.clientWidth, document.documentElement.scrollWidth <= innerWidth]);
  // Assert.
  assert.deepEqual(layout, [true, true]);
});

test("import_tagged_report_renders_tags_and_filters_by_tag", async t => {
  // Arrange.
  const page = await openPage(t);
  const hostile = "<img src=x>";
  const sarif = {
    version: "2.1.0",
    runs: [{
      tool: {
        driver: {
          name: "Tag scanner",
          rules: [
            { id: "SEC", properties: { tags: ["security", hostile] } },
            { id: "STY", properties: { tags: ["style"] } },
          ],
        },
      },
      results: [
        { ruleId: "SEC", level: "error", message: { text: "Security finding" } },
        { ruleId: "STY", level: "warning", message: { text: "Style finding" } },
      ],
    }],
  };
  await page.locator("#sarif-files").setInputFiles(sarifFile(sarif, "tagged.sarif"));
  await page.locator("#status").filter({ hasText: "Imported 1 report" }).waitFor();
  // Act.
  await page.locator('#tag-filters input[value="security"]').check();
  const visible = await page.locator(".finding").count();
  const tags = await page.locator(".finding .tag").allTextContents();
  await page.locator('#tag-filters input[value="style"]').check();
  const bothVisible = await page.locator(".finding").count();
  await page.locator("#clear").click();
  // Assert.
  assert.deepEqual(
    [visible, bothVisible, tags, await page.locator("img").count(), await page.locator(".finding").count()],
    [1, 2, ["security", hostile], 0, 5],
  );
});

test("export_rule_downloads_playground_zip_without_collapsing_group", async t => {
  // Arrange.
  const page = await openPage(t);
  const group = page.locator('.finding-group[aria-label="NO_TODO · rSpot"]');
  const button = group.getByRole("button", { name: "Export NO_TODO for playground" });
  // Act.
  const download = page.waitForEvent("download");
  await button.click();
  const file = await download;
  // Assert.
  assert.deepEqual([file.suggestedFilename(), await group.locator(".finding").first().isVisible()],
    ["rspot-NO_TODO-playground.zip", true]);
});

test("export_finding_downloads_single_file_playground_zip", async t => {
  // Arrange.
  const page = await openPage(t);
  const card = page.locator(".finding").filter({ hasText: "nested/checklist.txt" }).first();
  await card.locator("summary").click();
  const button = card.getByRole("button", { name: /Export NO_TODO for nested\/checklist\.txt/ });
  // Act.
  const download = page.waitForEvent("download");
  await button.click();
  const file = await download;
  // Assert.
  assert.equal(file.suggestedFilename(), "rspot-NO_TODO-checklist.txt-playground.zip");
});

test("toggle_theme_switches_dashboard_palette", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await page.getByRole("button", { name: "Switch to dark theme" }).click();
  // Assert.
  assert.equal(await page.locator("html").getAttribute("data-theme"), "dark");
});
