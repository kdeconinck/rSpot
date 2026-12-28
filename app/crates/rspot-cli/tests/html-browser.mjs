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
const invoke = format => spawnSync(cli, ["analyze", policy, source, "--format", format, "--no-cache"],
  { encoding: "utf8" });
const html = invoke("html");
assert.equal(html.status, 1, html.stderr);
await writeFile(join(folder, "index.html"), html.stdout);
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
  await page.locator("#level").selectOption("error");
  const errorCount = await page.locator(".finding").count();
  await page.locator("#query").fill("missing text");
  const empty = await page.locator(".empty").textContent();
  await page.locator("#clear").click();
  // Assert.
  assert.deepEqual([errorCount, empty, await page.locator(".finding").count()],
    [1, "No findings match these filters.", 3]);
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

test("open_mobile_dashboard_fits_viewport", async t => {
  // Arrange.
  const page = await openPage(t, { width: 375, height: 812 });
  // Act.
  const fits = await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth);
  // Assert.
  assert.equal(fits, true);
});

test("toggle_theme_switches_dashboard_palette", async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await page.getByRole("button", { name: "Switch to dark theme" }).click();
  // Assert.
  assert.equal(await page.locator("html").getAttribute("data-theme"), "dark");
});
