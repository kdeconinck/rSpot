// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Prepared view responses, independent failures, request reuse, and invalidation through the public controller. */
import assert from "node:assert/strict";
import { test } from "node:test";
import { createOverview } from "../overview.mjs";

const responses = {
  analyze: { ok: true, result: [{ ruleId: "A" }] },
  plan: { ok: true, result: { sources: [{}], crossPlan: [] } },
  tokenize: { ok: true, result: [{ source: "txt", data: { tokens: [{}] } }] },
  parse: { ok: true, result: [{ source: "txt", data: { matches: [{}], factMatches: [] } }] },
  inspectAll: { ok: true, result: { facts: [{ source: "txt", data: [{ name: "Item" }] }] } },
  test: { ok: true, result: [{ name: "inline", passed: true }] },
};

function prepare(overrides = {}) {
  const nodes = new Map();
  globalThis.document = { getElementById(id) {
    if (!nodes.has(id)) nodes.set(id, { textContent: "", setAttribute() {} });
    return nodes.get(id);
  } };
  const calls = [];
  const engine = Object.fromEntries(Object.entries(responses).map(([operation, response]) => [operation,
    async () => { calls.push(operation); return response; },
  ]));
  const app = { workspace: { definition: "rules", files: [{ path: "a.txt", text: "a" }] }, selected: 0 };
  const overview = createOverview(app, () => Object.assign(engine, overrides));
  return { overview, calls, app, nodes };
}

test("refresh_workspace_prepares_parse_and_facts_without_selecting_views", async () => {
  // Arrange.
  const { overview } = prepare();
  // Act.
  await overview.refresh();
  // Assert.
  assert.deepEqual([overview.get("parse").response, overview.get("inspectAll").response, overview.get("plan").response],
    [responses.parse, responses.inspectAll, responses.plan]);
});

test("refresh_workspace_populates_parse_and_fact_counts", async () => {
  // Arrange.
  const { overview, nodes } = prepare();
  // Act.
  await overview.refresh();
  // Assert.
  assert.deepEqual([nodes.get("parse-count").textContent, nodes.get("fact-count").textContent], ["1", "1"]);
});

test("refresh_workspace_populates_findings_without_opening_findings_view", async () => {
  // Arrange.
  const { overview, nodes } = prepare();
  // Act.
  await overview.refresh();
  // Assert.
  assert.deepEqual([nodes.get("diagnostic-count").textContent, nodes.get("metric-finding-count").textContent],
    ["1", "1"]);
});

test("refresh_analysis_receives_all_source_files", async () => {
  // Arrange.
  let analyzed;
  const { overview, app } = prepare({ analyze: async (_definition, files) => {
    analyzed = files;
    return responses.analyze;
  } });
  app.workspace.files.push({ path: "b.txt", text: "b" });
  // Act.
  await overview.refresh();
  // Assert.
  assert.deepEqual(analyzed.map(file => file.path), ["a.txt", "b.txt"]);
});

test("refresh_failed_analysis_marks_findings_counter_as_failed", async () => {
  // Arrange.
  const { overview, nodes } = prepare({ analyze: async () => ({ ok: false, errors: [] }) });
  // Act.
  await overview.refresh();
  // Assert.
  assert.equal(nodes.get("diagnostic-count").textContent, "!");
});

test("refresh_concurrent_requests_reuses_background_work", async () => {
  // Arrange.
  const { overview, calls } = prepare();
  // Act.
  await Promise.all([overview.refresh(), overview.refresh()]);
  // Assert.
  assert.deepEqual(calls, ["analyze", "plan", "inspectAll", "tokenize", "parse", "test"]);
});

test("refresh_prepared_workspace_reuses_completed_responses", async () => {
  // Arrange.
  const { overview, calls } = prepare();
  await overview.refresh();
  calls.length = 0;
  // Act.
  await overview.refresh();
  // Assert.
  assert.deepEqual(calls, []);
});

test("refresh_parse_transport_failure_still_prepares_facts", async () => {
  // Arrange.
  const { overview } = prepare({ parse: async () => { throw new Error("Unavailable"); } });
  // Act.
  await overview.refresh();
  // Assert.
  assert.deepEqual([overview.get("parse"), overview.get("inspectAll").response], [undefined, responses.inspectAll]);
});

test("refresh_parse_definition_error_retains_located_response", async () => {
  // Arrange.
  const failure = { ok: false, errors: [{ kind: "definition", message: "Invalid rule", span: { start: 0, end: 1 } }] };
  const { overview } = prepare({ parse: async () => failure });
  // Act.
  await overview.refresh();
  // Assert.
  assert.deepEqual(overview.get("parse").response, failure);
});

test("target_changed_clears_file_views_and_retains_workspace_results", async () => {
  // Arrange.
  const { overview } = prepare();
  const analysis = { ok: true, result: [] };
  overview.capture("analyze", analysis);
  await overview.refresh();
  // Act.
  overview.targetChanged();
  // Assert.
  assert.deepEqual([overview.get("parse"), overview.get("inspectAll").response, overview.get("test").response,
    overview.get("analyze").response], [undefined, responses.inspectAll, responses.test, analysis]);
});

test("invalidate_pending_preload_discards_obsolete_response", async () => {
  // Arrange.
  let finish;
  const delayed = new Promise(resolve => { finish = resolve; });
  const { overview, nodes } = prepare({ parse: () => delayed });
  const pending = overview.refresh();
  // Act.
  overview.invalidate();
  finish(responses.parse);
  await pending;
  // Assert.
  assert.deepEqual([overview.get("parse"), nodes.get("parse-count").textContent], [undefined, ""]);
});
