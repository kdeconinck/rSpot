// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Prepared view responses and live counters, with obsolete background requests discarded. */
import { definitionRequest } from "./workspace.mjs";

/** Prepares workspace findings, target-file views, and inline tests with their current responses and counters. */
export function createOverview(app, getEngine) {
  const node = id => document.getElementById(id);
  const prepared = new Map();
  const fileViews = ["tokenize", "parse"];
  let generation = 0;
  let refreshing;

  function capture(operation, response, elapsed = 0) {
    prepared.set(operation, { response, elapsed });
    const badge = { analyze: "diagnostic-count", plan: "plan-count", tokenize: "token-count", parse: "parse-count",
      inspectAll: "fact-count", test: "test-count" }[operation];
    if (!badge) return;
    if (!response.ok) {
      node(badge).textContent = "!";
      return;
    }
    if (operation === "analyze") {
      const count = String(response.result.length);
      node("metric-finding-count").textContent = count;
      node("diagnostic-count").textContent = count;
    }
    if (operation === "plan") {
      node("plan-count").textContent = String(response.result.sources.length + response.result.crossPlan.length);
    }
    if (operation === "tokenize") {
      const count = String(response.result.reduce((sum, item) => sum + item.data.tokens.length, 0));
      node("metric-token-count").textContent = count;
      node("token-count").textContent = count;
    }
    if (operation === "test") {
      const passed = response.result.filter(item => item.passed).length;
      node("metric-test-count").textContent = `${passed} / ${response.result.length}`;
      node("test-count").textContent = String(response.result.length);
      node("metric-tests").setAttribute("aria-invalid", String(passed !== response.result.length));
    }
    if (operation === "parse") {
      const count = response.result.reduce((sum, item) => sum + item.data.matches.length
        + (item.data.factMatches?.length ?? 0), 0);
      node("parse-count").textContent = String(count);
    }
    if (operation === "inspectAll") {
      const count = response.result.facts.reduce((sum, item) => sum + item.data.length, 0);
      node("fact-count").textContent = String(count);
    }
  }

  function refresh() {
    if (refreshing?.generation === generation) return refreshing.promise;
    const engine = getEngine();
    if (!engine) return Promise.resolve();
    const ws = app.workspace;
    if (!ws.definition.trim() && !(ws.definitions?.length) && !ws.files.length) return Promise.resolve();
    const current = generation;
    const definition = definitionRequest(app.workspace);
    const file = app.workspace.files[app.selected];
    const operations = ["analyze", "plan", "inspectAll", ...(file ? fileViews : []), "test"]
      .filter(operation => !prepared.has(operation));
    const state = { generation: current };
    state.promise = Promise.allSettled(operations.map(async operation => {
      const started = performance.now();
      const target = ["analyze", "inspectAll"].includes(operation) ? app.workspace.files : file;
      const response = operation === "plan" ? await engine.plan(definition)
        : operation === "test" ? await engine.test(definition)
          : await engine[operation](definition, target);
      if (current === generation) capture(operation, response, performance.now() - started);
    })).then(() => { if (refreshing === state) refreshing = null; });
    refreshing = state;
    return state.promise;
  }

  return {
    capture, refresh,
    get(operation) { return prepared.get(operation); },
    targetChanged() {
      generation++;
      for (const operation of fileViews) prepared.delete(operation);
      node("metric-token-count").textContent = "—";
      for (const id of ["token-count", "parse-count"]) node(id).textContent = "";
    },
    invalidate() {
      generation++;
      prepared.clear();
      for (const id of ["metric-finding-count", "metric-token-count", "metric-test-count"]) node(id).textContent = "—";
      for (const id of ["plan-count", "token-count", "parse-count", "fact-count", "test-count"]) {
        node(id).textContent = "";
      }
    },
  };
}
