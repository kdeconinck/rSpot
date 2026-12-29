// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Shared safe DOM primitives and result routing for the developer workbench. */
import { renderDiagnostics, renderErrors } from "./diagnostics.mjs";
import { renderDebugResults, renderTestResults } from "./results.mjs";
import { renderPlanResults } from "./plan.mjs";
import { renderWorkspaceFacts } from "./facts.mjs";

/** Creates a text-only element; source text is never interpreted as HTML. */
export function dom(tag, text, className) {
  const node = document.createElement(tag);
  if (text !== undefined) node.textContent = text;
  if (className) node.className = className;
  return node;
}

/** Renders a table with semantic column headers, allowing safe DOM nodes as cell values. */
export function resultTable(headings, rows) {
  const table = dom("table", undefined, "result-table");
  const head = dom("thead");
  const titles = dom("tr");
  for (const title of headings) {
    const cell = dom("th", title);
    cell.scope = "col";
    titles.append(cell);
  }
  head.append(titles);
  table.append(head);
  const body = dom("tbody");
  for (const row of rows) {
    const line = dom("tr");
    for (const value of row) {
      const cell = dom("td");
      cell.append(value && typeof value === "object" && value.nodeType
        ? value : document.createTextNode(String(value ?? "")));
      line.append(cell);
    }
    body.append(line);
  }
  table.append(body);
  return table;
}

/** Creates a keyboard-accessible link to a span in the workspace editors. */
export function spanLink(label, target, context, className = "jump") {
  const link = dom("button", label, className);
  link.type = "button";
  link.title = "Jump to source";
  link.addEventListener("click", () => context.navigate(target));
  return link;
}

/** Displays an actionable empty state instead of an empty results panel. */
export function emptyResults(container, title, description, symbol = "✓") {
  const node = dom("div", undefined, "empty-state");
  node.append(dom("div", symbol, "empty-icon"), dom("h3", title), dom("p", description));
  container.append(node);
}

/** Returns exact source text from UTF-8 byte offsets supplied by the engine. */
export function spanText(file, span) {
  const bytes = new TextEncoder().encode(file?.text ?? "");
  return new TextDecoder().decode(bytes.subarray(span.start, span.end));
}

/** Filters against the complete record so fields hidden from a compact view remain searchable. */
export function includesQuery(record, query) {
  return !query || JSON.stringify(record).toLowerCase().includes(query.toLowerCase());
}

/** Renders the active operation with filtering and source navigation, preserving the engine response. */
export function renderResponse(container, operation, response, context) {
  container.replaceChildren();
  if (!response.ok) return renderErrors(container, response.errors, context);
  if (operation === "analyze") return renderDiagnostics(container, response.result, context);
  if (operation === "plan") return renderPlanResults(container, response.result, context);
  if (operation === "inspectAll") return renderWorkspaceFacts(container, response.result, context);
  if (operation === "test") return renderTestResults(container, response.result, context);
  renderDebugResults(container, operation, response.result, context);
}
