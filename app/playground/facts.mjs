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

function renderUniqueSection(container, buckets, query) {
  const visible = buckets.filter(item => includesQuery(item, query));
  if (!visible.length) return 0;
  const section = dom("section", undefined, "plan-section");
  const heading = dom("div", undefined, "plan-heading");
  heading.append(dom("h3", "Unique buckets"), dom("span", String(visible.length), "count"));
  section.append(heading);
  for (const bucket of visible) {
    const node = dom("div", undefined, "plan-card");
    const key = bucket.keyFields.map((field, idx) => `${field}=${bucket.key[idx]}`).join(", ");
    const status = bucket.duplicates.length ? `${bucket.duplicates.length} dup` : "unique";
    const title = dom("div", undefined, "plan-title");
    title.append(dom("span", status, `plan-badge${bucket.duplicates.length ? " warn" : ""}`),
      dom("strong", `${bucket.ruleId} [${key}]`));
    node.append(title);
    const chips = dom("div", undefined, "plan-chips");
    chips.append(dom("span", `kept: ${bucket.kept.path}:${bucket.kept.line}`, "field-chip"));
    for (const dup of bucket.duplicates) {
      chips.append(dom("span", `dup: ${dup.path}:${dup.line}`, "field-chip"));
    }
    node.append(chips);
    section.append(node);
  }
  container.append(section);
  return visible.length;
}

function renderGroupSection(container, groups, query) {
  const visible = groups.filter(item => includesQuery(item, query));
  if (!visible.length) return 0;
  const section = dom("section", undefined, "plan-section");
  const heading = dom("div", undefined, "plan-heading");
  heading.append(dom("h3", "Group traces"), dom("span", String(visible.length), "count"));
  section.append(heading);
  for (const group of visible) {
    const node = dom("div", undefined, "plan-card");
    const key = group.by.map((field, idx) => `${field}=${group.key[idx]}`).join(", ");
    const title = dom("div", undefined, "plan-title");
    title.append(dom("span", group.violated ? "violated" : "ok", `plan-badge${group.violated ? " warn" : ""}`),
      dom("strong", `${group.ruleId} [${key}] · count=${group.count}`));
    node.append(title);
    const chips = dom("div", undefined, "plan-chips");
    for (const sec of group.secondaryCounts) {
      chips.append(dom("span", `count(${sec.target})=${sec.count}`, "field-chip"));
    }
    chips.append(dom("span", `rep: ${group.representative.path}:${group.representative.line}`, "field-chip"));
    node.append(chips);
    section.append(node);
  }
  container.append(section);
  return visible.length;
}

function renderJoinSection(container, joins, query) {
  const visible = joins.filter(item => includesQuery(item, query));
  if (!visible.length) return 0;
  const section = dom("section", undefined, "plan-section");
  const heading = dom("div", undefined, "plan-heading");
  heading.append(dom("h3", "Join traces"), dom("span", String(visible.length), "count"));
  section.append(heading);
  for (const trace of visible) {
    const node = dom("div", undefined, "plan-card");
    const title = dom("div", undefined, "plan-title");
    title.append(dom("span", trace.kind, "plan-badge"),
      dom("strong", `${trace.ruleId}: ${trace.left} ${trace.relation} ${trace.right}`));
    node.append(title);
    const chips = dom("div", undefined, "plan-chips");
    for (const entry of trace.entries) {
      const outcome = entry.exemptedBy ? `exempted (${entry.exemptedBy})` : entry.violated ? "violated" : "ok";
      const parent = entry.parent ? ` parent=${entry.parent.name}:${entry.parent.line}` : "";
      chips.append(dom("span", `${entry.left.path}:${entry.left.line} matched=${entry.matched} ${outcome}${parent}`,
        "field-chip"));
    }
    node.append(chips);
    section.append(node);
  }
  container.append(section);
  return visible.length;
}

/** Renders workspace-wide facts (including derived and transitive facts) and cross-file rule traces. */
export function renderWorkspaceFacts(container, data, context) {
  if (context.mode === "raw") {
    container.append(dom("pre", JSON.stringify(data, null, 2), "json-output"));
    return;
  }
  let count = 0;
  for (const { source, data: facts } of data.facts) {
    const visible = facts.filter(item => includesQuery(item, context.query));
    if (!visible.length) continue;
    const group = dom("div", undefined, "source-group");
    group.append(dom("strong", source), dom("span", `workspace · ${visible.length} fact(s)`));
    container.append(group);
    count += renderFactCards(container, visible, context);
  }
  count += renderUniqueSection(container, data.unique, context.query);
  count += renderGroupSection(container, data.groups, context.query);
  count += renderJoinSection(container, data.joins, context.query);
  if (!count) {
    const empty = dom("div", undefined, "empty-state");
    empty.append(dom("div", "⌕", "empty-icon"), dom("h3", "No matching facts or traces"),
      dom("p", "Add a fact, derive, unique, group, or join rule to inspect workspace records."));
    container.append(empty);
  }
}
