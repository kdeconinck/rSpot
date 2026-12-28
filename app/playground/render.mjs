// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Text-only DOM rendering of engine models; workspace text is never interpreted as markup. */
function element(tag, text) {
  const node = document.createElement(tag);
  if (text !== undefined) node.textContent = text;
  return node;
}

function table(headings, rows) {
  const node = element("table");
  const head = element("thead");
  const titles = element("tr");
  for (const title of headings) {
    const cell = element("th", title);
    cell.scope = "col";
    titles.append(cell);
  }
  head.append(titles);
  node.append(head);
  const body = element("tbody");
  for (const row of rows) {
    const line = element("tr");
    for (const value of row) line.append(element("td", String(value ?? "")));
    body.append(line);
  }
  node.append(body);
  return node;
}

function tree(label, value) {
  if (value === null || typeof value !== "object") return element("pre", `${label}: ${JSON.stringify(value)}`);
  const node = element("details");
  node.open = true;
  node.append(element("summary", label));
  for (const [key, child] of Object.entries(value)) node.append(tree(key, child));
  return node;
}

const location = span => span ? `${span.start}..${span.end}` : "";

/** Renders diagnostics, tokens, parse trees, facts, tests, or structured engine errors. */
export function renderResponse(container, operation, response) {
  container.replaceChildren();
  if (!response.ok) {
    container.append(table(["Kind", "Path / subject", "Byte span", "Message"], response.errors.map(error => [
      error.kind, error.path ?? error.subject ?? "rules.rspot", location(error.span), error.message,
    ])));
    return;
  }
  if (response.result.length === 0) {
    container.append(element("p", operation === "test" ? "No inline tests defined." : "No results."));
    return;
  }
  if (operation === "analyze") {
    container.append(table(["Level", "Rule", "Location", "Message", "Why"], response.result.map(item => [
      item.severity, item.ruleId, `${item.path}:${item.startLine}:${item.startColumn}`, item.message, item.why,
    ])));
  } else if (operation === "test") {
    container.append(table(["Result", "Test", "Details"], response.result.map(item => [
      item.passed ? "PASS" : "FAIL", item.name, item.failure,
    ])));
  } else {
    for (const { source, data } of response.result) {
      container.append(element("h3", source));
      if (operation === "tokenize") {
        const definitions = new Map(data.definitions.map(item => [item.id, item.pattern]));
        const rows = data.tokens.map(item => [item.span.start, item.span.end, definitions.get(item.id), item.text]);
        rows.push(...data.unknown.map(span => [span.start, span.end, "Unknown", ""]));
        rows.sort((a, b) => a[0] - b[0]);
        container.append(table(["Start byte", "End byte", "Token", "Text"], rows));
      } else {
        container.append(tree(operation === "parse" ? "Parse tree" : "Facts", data));
      }
    }
  }
}
