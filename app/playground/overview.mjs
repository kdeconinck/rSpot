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
  const fileViews = ["tokenize", "parse", "inspect"];
  let generation = 0;
  let refreshing;

  function capture(operation, response, elapsed = 0) {
    prepared.set(operation, { response, elapsed });
    const badge = { analyze: "diagnostic-count", tokenize: "token-count", parse: "parse-count",
      inspect: "fact-count", test: "test-count" }[operation];
    if (!response.ok) {
      node(badge).textContent = "!";
      return;
    }
    if (operation === "analyze") {
      const count = String(response.result.length);
      node("metric-finding-count").textContent = count;
      node("diagnostic-count").textContent = count;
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
    if (operation === "parse" || operation === "inspect") {
      const count = response.result.reduce((sum, item) => sum
        + (operation === "parse" ? item.data.matches.length : item.data.length), 0);
      node(operation === "parse" ? "parse-count" : "fact-count").textContent = String(count);
    }
  }

  function refresh() {
    if (refreshing?.generation === generation) return refreshing.promise;
    const engine = getEngine();
    if (!engine) return Promise.resolve();
    const current = generation;
    const definition = definitionRequest(app.workspace);
    const file = app.workspace.files[app.selected];
    const operations = ["analyze", ...(file ? fileViews : []), "test"].filter(operation => !prepared.has(operation));
    const state = { generation: current };
    state.promise = Promise.allSettled(operations.map(async operation => {
      const started = performance.now();
      const response = await engine[operation](definition, operation === "analyze" ? app.workspace.files : file);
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
      for (const id of ["token-count", "parse-count", "fact-count"]) node(id).textContent = "";
    },
    invalidate() {
      generation++;
      prepared.clear();
      for (const id of ["metric-finding-count", "metric-token-count", "metric-test-count"]) node(id).textContent = "—";
      for (const id of ["token-count", "parse-count", "fact-count", "test-count"]) node(id).textContent = "";
    },
  };
}
