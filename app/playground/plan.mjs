// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Definition plan renderer showing imports, sources, presets, topological cross-fact order, and rules. */
import { dom, emptyResults, includesQuery } from "./render.mjs";

function planSection(title, count) {
  const section = dom("section", undefined, "plan-section");
  const heading = dom("div", undefined, "plan-heading");
  heading.append(dom("h3", title), dom("span", String(count), "count"));
  section.append(heading);
  return section;
}

function renderImports(container, imports, query) {
  const visible = imports.filter(item => includesQuery(item, query));
  if (!visible.length) return 0;
  const section = planSection("Imports (load order)", visible.length);
  for (const [index, entry] of visible.entries()) {
    const node = dom("div", undefined, "plan-card");
    node.append(dom("strong", `${index + 1}. ${entry.path}`));
    if (entry.imports.length) {
      const list = dom("div", undefined, "plan-chips");
      for (const target of entry.imports) list.append(dom("span", `import "${target}"`, "field-chip"));
      node.append(list);
    }
    section.append(node);
  }
  container.append(section);
  return visible.length;
}

function renderSources(container, sources, query) {
  const visible = sources.filter(item => includesQuery(item, query));
  if (!visible.length) return 0;
  const section = planSection("Sources", visible.length);
  for (const item of visible) {
    const node = dom("div", undefined, "plan-card");
    const title = dom("div", undefined, "plan-title");
    title.append(dom("strong", item.name), dom("span", `from: ${item.includes.join(", ")}`, "muted"));
    node.append(title);
    const chips = dom("div", undefined, "plan-chips");
    if (item.excludes.length) chips.append(dom("span", `excluding: ${item.excludes.join(", ")}`, "field-chip"));
    if (item.presets.length) chips.append(dom("span", `presets: ${item.presets.join(", ")}`, "field-chip"));
    chips.append(dom("span", `${item.comments} comment · ${item.strings} str · ${item.interpolations} interp`,
      "field-chip"));
    chips.append(dom("span", `${item.tokens} tokens · ${item.patterns} patterns · ${item.facts} facts`, "field-chip"));
    chips.append(dom("span", `${item.forbidRules} forbid · ${item.factRules} for each · ${item.uniqueRules} unique`,
      "field-chip"));
    node.append(chips);
    section.append(node);
  }
  container.append(section);
  return visible.length;
}

function renderCrossPlan(container, steps, query) {
  const visible = steps.filter(item => includesQuery(item, query));
  if (!visible.length) return 0;
  const labels = new Map(steps.map(item => [item.index, item.label]));
  const section = planSection("Cross-fact plan (topological order)", visible.length);
  for (const step of visible) {
    const node = dom("div", undefined, "plan-card");
    const title = dom("div", undefined, "plan-title");
    title.append(dom("span", step.kind, "plan-badge"), dom("strong", `${step.index + 1}. ${step.label}`));
    node.append(title);
    if (step.dependencies.length) {
      const chips = dom("div", undefined, "plan-chips");
      for (const dep of step.dependencies) {
        chips.append(dom("span", `← ${dep + 1}. ${labels.get(dep) ?? dep}`, "field-chip"));
      }
      node.append(chips);
    }
    section.append(node);
  }
  container.append(section);
  return visible.length;
}

function renderTopLevelRules(container, plan, query) {
  const entries = [
    ...plan.joins.map(item => ({ kind: item.kind, text: `${item.ruleId}: ${item.left} ${item.relation} ${item.right}`
      + (item.exemptions ? ` (${item.exemptions} unless)` : ""), raw: item })),
    ...plan.groups.map(item => ({ kind: "group", text: `${item.ruleId}: ${item.target} by (${item.by.join(", ")})`,
      raw: item })),
    ...plan.queries.map(item => ({ kind: "for each", text: `${item.ruleId}: ${item.var} in ${item.target}`,
      raw: item })),
  ].filter(item => includesQuery(item.raw, query));
  if (!entries.length) return 0;
  const section = planSection("Top-level rules", entries.length);
  for (const entry of entries) {
    const node = dom("div", undefined, "plan-card plan-inline");
    node.append(dom("span", entry.kind, "plan-badge"), dom("span", entry.text));
    section.append(node);
  }
  container.append(section);
  return entries.length;
}

/** Renders the lowered definition plan including imports, presets, cross-fact order, and top-level rules. */
export function renderPlanResults(container, plan, context) {
  if (context.mode === "raw") {
    container.append(dom("pre", JSON.stringify(plan, null, 2), "json-output"));
    return;
  }
  let count = 0;
  count += renderImports(container, plan.imports, context.query);
  count += renderSources(container, plan.sources, context.query);
  count += renderCrossPlan(container, plan.crossPlan, context.query);
  count += renderTopLevelRules(container, plan, context.query);
  if (!count) emptyResults(container, "No matching plan entries", "Try clearing the search filter.", "⌕");
}
