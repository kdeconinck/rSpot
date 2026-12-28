// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Fact membership cards and a typed inspector; connections indicate source membership, never inferred joins. */
import { dom, includesQuery, spanLink } from "./render.mjs";

function inspectorRow(label, value) {
  const row = dom("div", undefined, "inspector-row");
  row.append(dom("span", label), dom("code", value));
  return row;
}

function inspectRecord(inspector, fact, context) {
  inspector.replaceChildren();
  inspector.append(dom("h3", `Node inspector · ${fact.name}`, "inspector-heading"));
  inspector.append(dom("p", "EXTRACTED FIELDS", "inspector-section"));
  for (const [key, value] of Object.entries(fact.fields)) {
    inspector.append(inspectorRow(`${key} (${typeof value})`, JSON.stringify(value)));
  }
  inspector.append(dom("p", "SOURCE METADATA", "inspector-section"));
  for (const [label, value] of [
    ["File", fact.path], ["Directory", fact.dir || "."], ["Name", fact.fileName], ["Extension", fact.ext],
    ["Line", String(fact.line)], ["Byte span", `${fact.span.start}..${fact.span.end}`],
  ]) inspector.append(inspectorRow(label, value));
  const link = dom("div", undefined, "inspector-link");
  link.append(spanLink(`Jump to ${fact.path}:${fact.line} ↗`, { path: fact.path, span: fact.span }, context));
  inspector.append(link);
}

function recordCard(fact, index) {
  const node = dom("button", undefined, "fact-node");
  node.type = "button";
  node.setAttribute("aria-label", `Inspect ${fact.name} ${index + 1} at line ${fact.line}`);
  const heading = dom("span", undefined, "fact-node-heading");
  heading.append(dom("strong", `${fact.name} #${index + 1}`), dom("span", "fact", "node-number"));
  node.append(heading);
  const fields = dom("span", undefined, "fact-fields");
  const keys = [...new Set(["verb", "path", "has_tag", ...Object.keys(fact.fields)])]
    .filter(key => key in fact.fields).slice(0, 3);
  for (const key of keys) {
    const text = JSON.stringify(fact.fields[key]);
    fields.append(dom("span", `${key}: ${text.length > 70 ? `${text.slice(0, 67)}…` : text}`, "field-chip"));
  }
  if (!keys.length) fields.append(dom("span", "No captured fields", "muted"));
  const location = `line ${fact.line} · bytes ${fact.span.start}..${fact.span.end}`;
  node.append(fields, dom("span", location, "fact-node-location"));
  return node;
}

/** Renders selectable records as children of their source plan, retaining full metadata in the inspector. */
export function renderFactCards(container, data, context) {
  const facts = data.filter(item => includesQuery(item, context.query));
  if (!facts.length) return 0;
  const canvas = dom("div", undefined, "fact-canvas");
  const list = dom("div", undefined, "fact-list");
  const inspector = dom("aside", undefined, "fact-inspector");
  inspector.setAttribute("aria-label", "Fact inspector");
  const nodes = facts.map((fact, index) => {
    const node = recordCard(fact, index);
    node.addEventListener("click", () => {
      nodes.forEach(item => item.setAttribute("aria-pressed", String(item === node)));
      inspectRecord(inspector, fact, context);
    });
    node.setAttribute("aria-pressed", String(index === 0));
    list.append(node);
    return node;
  });
  inspectRecord(inspector, facts[0], context);
  canvas.append(list, inspector);
  container.append(canvas);
  return facts.length;
}
