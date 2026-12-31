// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Visual execution plan renderer showing phases, sources, facts, dependencies, rules, and rationale. */
import { dom, emptyResults, includesQuery } from "./render.mjs";
import { createPlanExpander } from "./plan-expand.mjs";

function plural(count, singular, many) {
  return `${count} ${count === 1 ? singular : many}`;
}

function formatRelation(relation) {
  return relation === "same line as" ? "on the same line as" : relation;
}

function formatPerFileRuleDetail(rule) {
  if (rule.kind === "forbid") {
    let text = "flags matching code pattern";
    if (rule.hasFilter) text += " when condition holds";
    const report = /report\s+(\S+)/u.exec(rule.detail ?? "");
    if (report) text += `, report ${report[1]}`;
    return text;
  }
  if (rule.kind === "for each") {
    const match = /^for each \S+ in (\S+)/u.exec(rule.detail ?? "");
    const fact = match ? match[1] : rule.detail;
    return `checks each ${fact} fact${rule.hasFilter ? " when condition holds" : ""}`;
  }
  return rule.detail ?? "";
}

/** Collects deduplicated rule tags by rule ID from a compiled plan response. */
export function collectRuleTags(plan) {
  const map = new Map();
  const add = (id, tags) => {
    if (!id || !tags?.length) return;
    const list = map.get(id) ?? [];
    for (const tag of tags) if (!list.includes(tag)) list.push(tag);
    map.set(id, list);
  };
  for (const source of plan?.sources ?? []) for (const rule of source.rules ?? []) add(rule.id, rule.tags);
  for (const rule of plan?.uniqueRules ?? []) add(rule.ruleId, rule.tags);
  for (const rule of plan?.joins ?? []) add(rule.ruleId, rule.tags);
  for (const rule of plan?.groups ?? []) add(rule.ruleId, rule.tags);
  for (const rule of plan?.queries ?? []) add(rule.ruleId, rule.tags);
  for (const rule of plan?.requireAny ?? []) add(rule.ruleId, rule.tags);
  return map;
}

function collectRuleCounts(plan) {
  const counts = { error: 0, warn: 0, info: 0 };
  const add = sev => { counts[sev] = (counts[sev] ?? 0) + 1; };
  for (const source of plan.sources) for (const rule of source.rules ?? []) add(rule.severity);
  for (const rule of plan.uniqueRules ?? []) add(rule.severity);
  for (const rule of plan.joins ?? []) add(rule.severity);
  for (const rule of plan.groups ?? []) add(rule.severity);
  for (const rule of plan.queries ?? []) add(rule.severity);
  for (const rule of plan.requireAny ?? []) add(rule.severity);
  return counts;
}

function collectCrossRules(plan) {
  const items = [];
  for (const rule of plan.uniqueRules ?? []) {
    items.push({
      id: rule.ruleId, severity: rule.severity, kind: "unique",
      detail: `requires unique ${rule.source}.${rule.fact} by (${rule.by.join(", ")})`,
      tags: rule.tags ?? [], excludes: rule.excludes ?? [], exemptions: [], why: rule.why, raw: rule,
    });
  }
  for (const source of plan.sources) {
    for (const rule of (source.rules ?? []).filter(entry => entry.deferred)) {
      items.push({
        id: rule.id, severity: rule.severity, kind: "deferred",
        detail: `${formatPerFileRuleDetail(rule)} (after derive/compute)`,
        tags: rule.tags ?? [], excludes: rule.excludes ?? [], exemptions: [], why: rule.why, fix: rule.fix, raw: rule,
      });
    }
  }
  for (const rule of plan.joins ?? []) {
    const key = rule.on?.length ? ` on (${rule.on.join(", ")})` : "";
    const relation = formatRelation(rule.relation);
    const detail = rule.kind === "require"
      ? rule.relation === "matching"
        ? `requires every ${rule.left} to match a ${rule.right}${key}`
        : `requires every ${rule.left} to be ${relation} ${rule.right}${key}`
      : `forbids ${rule.left} ${relation} ${rule.right}${key}`;
    items.push({
      id: rule.ruleId, severity: rule.severity, kind: rule.kind,
      detail,
      tags: rule.tags ?? [], excludes: [], exemptions: rule.exemptionLabels ?? [], why: rule.why, raw: rule,
    });
  }
  for (const rule of plan.groups ?? []) {
    const extra = rule.counts?.length ? ` [also counts: ${rule.counts.join(", ")}]` : "";
    items.push({
      id: rule.ruleId, severity: rule.severity, kind: "group",
      detail: `groups ${rule.target} by (${rule.by.join(", ")}) and checks counts${extra}`,
      tags: rule.tags ?? [], excludes: [], exemptions: [], why: rule.why, raw: rule,
    });
  }
  for (const rule of plan.queries ?? []) {
    const where = rule.hasFilter ? " when condition holds" : "";
    items.push({
      id: rule.ruleId, severity: rule.severity, kind: "for each",
      detail: `checks each ${rule.target} fact${where}`,
      tags: rule.tags ?? [], excludes: [], exemptions: [], why: rule.why, raw: rule,
    });
  }
  for (const rule of plan.requireAny ?? []) {
    items.push({
      id: rule.ruleId, severity: rule.severity, kind: "require any",
      detail: `requires at least one ${rule.target} fact`,
      tags: rule.tags ?? [], excludes: [], exemptions: [], why: rule.why, raw: rule,
    });
  }
  return items;
}

function renderPipelineOverview(container, plan, crossRules, expander) {
  const counts = collectRuleCounts(plan);
  const totalRules = counts.error + counts.warn + counts.info;
  const totalFacts = plan.sources.reduce((sum, item) => sum + (item.facts?.length ?? 0), 0);
  const stages = [
    { step: 1, title: "Scan & extract", meta: `${plural(plan.sources.length, "source", "sources")}`
      + (totalFacts ? ` · ${plural(totalFacts, "fact", "facts")}` : "") },
  ];
  if (plan.crossPlan.length) {
    stages.push({ step: stages.length + 1, title: "Derive & compute",
      meta: plural(plan.crossPlan.length, "step", "steps") });
  }
  if (crossRules.length) {
    stages.push({ step: stages.length + 1, title: "Cross-file rules",
      meta: plural(crossRules.length, "rule", "rules") });
  }

  const card = dom("section", undefined, "plan-overview");
  const flow = dom("div", undefined, "plan-flow");
  for (const [index, stage] of stages.entries()) {
    if (index > 0) flow.append(dom("span", "→", "plan-arrow"));
    const node = dom("div", undefined, "plan-stage");
    node.append(dom("span", String(stage.step), "plan-stage-num"));
    const body = dom("div");
    body.append(dom("strong", stage.title), dom("span", stage.meta, "muted"));
    node.append(body);
    flow.append(node);
  }
  card.append(flow);

  const summary = [];
  if (counts.error) summary.push(plural(counts.error, "error", "errors"));
  if (counts.warn) summary.push(plural(counts.warn, "warning", "warnings"));
  if (counts.info) summary.push(plural(counts.info, "info", "info"));
  const text = totalRules
    ? `This suite defines ${plural(totalRules, "rule", "rules")} (${summary.join(", ")}).`
    : "This suite defines no rules yet.";
  card.append(dom("p", `${text} Dry run: shows what will run without scanning any files.`, "plan-lead"));
  if (expander.hasInteractiveCalls()) {
    const bar = dom("div", undefined, "plan-exp-toolbar");
    bar.append(dom("span", "Click any highlighted helper call below to expand it in place.", "plan-exp-hint"));
    const button = dom("button", "Expand all", "plan-exp-global-btn");
    button.type = "button";
    let allExpanded = false;
    button.addEventListener("click", () => expander.setAll(!allExpanded));
    expander.onChange(({ all }) => {
      allExpanded = all;
      button.textContent = all ? "Collapse all" : "Expand all";
      button.setAttribute("aria-pressed", String(all));
    });
    bar.append(button);
    card.append(bar);
  }
  container.append(card);
}

function planSection(title, count, subtitle) {
  const section = dom("section", undefined, "plan-section");
  const heading = dom("div", undefined, "plan-heading");
  heading.append(dom("h3", title), dom("span", String(count), "count"));
  section.append(heading);
  if (subtitle) section.append(dom("p", subtitle, "plan-subtitle"));
  return section;
}

function severityPill(severity) {
  const level = severity ?? "info";
  return dom("span", level, `plan-sev plan-sev-${level}`);
}

function renderRuleRow(rule, expansions = [], scopeLabel = "where", expander = null) {
  const row = dom("div", undefined, "plan-rule-row");
  const head = dom("div", undefined, "plan-title");
  head.append(severityPill(rule.severity), dom("strong", rule.id, "plan-rule-id"));
  if (rule.detail) head.append(dom("span", rule.detail, "plan-rule-detail"));
  row.append(head);
  const chips = [];
  for (const tag of rule.tags ?? []) chips.push(`tag: ${tag}`);
  for (const glob of rule.excludes ?? []) chips.push(`excluding: ${glob}`);
  for (const ex of rule.exemptions ?? []) chips.push(ex);
  if (chips.length) {
    const list = dom("div", undefined, "plan-chips");
    for (const label of chips) list.append(dom("span", label, "plan-chip"));
    row.append(list);
  }
  if (rule.why) row.append(dom("p", `Why: ${rule.why}`, "plan-why"));
  if (expander) {
    for (const entry of expansions) row.append(expander.createWidget(entry, scopeLabel));
  }
  return row;
}

function renderImports(container, imports, query) {
  if (imports.length <= 1) return 0;
  const visible = imports.filter(item => includesQuery(item, query));
  if (!visible.length) return 0;
  const section = planSection("Definition files (load order)", visible.length,
    "Loaded in dependency-first order so imported declarations exist before dependents.");
  for (const [index, entry] of visible.entries()) {
    const node = dom("div", undefined, "plan-card");
    node.append(dom("strong", `${index + 1}. ${entry.path}`));
    if (entry.imports.length) {
      const list = dom("div", undefined, "plan-chips");
      for (const target of entry.imports) list.append(dom("span", `imports "${target}"`, "plan-chip"));
      node.append(list);
    }
    section.append(node);
  }
  container.append(section);
  return visible.length;
}

function ignoredChips(ignored) {
  const chips = [];
  if (ignored?.comments?.length) chips.push(`ignore comments: ${ignored.comments.join(", ")}`);
  if (ignored?.strings?.length) chips.push(`ignore strings: ${ignored.strings.join(", ")}`);
  if (ignored?.interpolations) chips.push(`${plural(ignored.interpolations, "interpolation", "interpolations")}`);
  return chips;
}

function factLabel(fact) {
  const base = fact.fields?.length ? `${fact.name}(${fact.fields.join(", ")})` : fact.name;
  const extras = [];
  if (fact.computed?.length) extras.push(`computed: ${fact.computed.join(", ")}`);
  if (fact.deferred?.length) extras.push(`cross-fact: ${fact.deferred.join(", ")}`);
  return extras.length ? `${base} [${extras.join("; ")}]` : base;
}

function renderPlanDefinitions(container, defines, expander, query) {
  if (!defines?.length) return 0;
  const visible = defines.filter(item => includesQuery(item, query));
  if (!visible.length) return 0;
  const section = planSection("Definitions", visible.length,
    "Reusable helpers. Click calls inside rules or facts below to expand them step by step.");
  for (const def of visible) {
    const node = dom("div", undefined, "plan-card plan-def-card");
    const row = dom("div", undefined, "plan-def-row");
    row.append(dom("code", `${def.name}(${(def.params ?? []).join(", ")}) = ${def.body}`, "plan-code"));
    const uses = expander.totalCallsForDefine(def.name);
    if (uses > 0) row.append(dom("span", plural(uses, "call site", "call sites"), "plan-chip"));
    node.append(row);
    section.append(node);
  }
  container.append(section);
  return visible.length;
}

function renderFileSets(container, fileSets, query) {
  if (!fileSets?.length) return 0;
  const visible = fileSets.filter(item => includesQuery(item, query));
  if (!visible.length) return 0;
  const section = planSection("File sets", visible.length,
    "Named glob sets expanded into each referencing source before file discovery.");
  for (const fileSet of visible) {
    const node = dom("div", undefined, "plan-card");
    const excludes = fileSet.excludes?.length ? ` excluding ${fileSet.excludes.join(", ")}` : "";
    node.append(dom("strong", `${fileSet.name} = ${fileSet.includes.join(", ")}${excludes}`));
    section.append(node);
  }
  container.append(section);
  return visible.length;
}

function renderPatterns(container, patterns, query) {
  if (!patterns?.length) return 0;
  const visible = patterns.filter(item => includesQuery(item, query));
  if (!visible.length) return 0;
  const section = planSection("Patterns", visible.length,
    "Top-level reusable patterns shared across sources and imports.");
  for (const pattern of visible) {
    const node = dom("div", undefined, "plan-card");
    node.append(dom("strong", pattern.body));
    section.append(node);
  }
  container.append(section);
  return visible.length;
}

function sourceMatchesQuery(item, expander, query) {
  if (includesQuery(item, query)) return true;
  for (const fact of item.facts ?? []) {
    if (expander.matchForFact(item.name, fact.name).some(entry => includesQuery(entry, query))) return true;
  }
  for (const rule of item.rules ?? []) {
    if (expander.matchForRule(item.name, rule).some(entry => includesQuery(entry, query))) return true;
  }
  return false;
}

function renderSources(container, sources, expander, query) {
  const visible = sources.filter(item => sourceMatchesQuery(item, expander, query));
  if (!visible.length) return 0;
  const section = planSection("1. Scan & extract", visible.length,
    "Each source matches files by glob, skips ignored syntax, extracts facts, and runs per-file rules.");
  for (const item of visible) {
    const node = dom("div", undefined, "plan-card");
    const title = dom("div", undefined, "plan-title");
    title.append(dom("strong", item.name, "plan-source-name"),
      dom("span", item.includes.join(", "), "plan-glob"));
    node.append(title);

    const meta = [];
    if (item.fileSet) meta.push(`file set: ${item.fileSet}`);
    if (item.excludes?.length) meta.push(`excluding: ${item.excludes.join(", ")}`);
    if (item.presets?.length) meta.push(`presets: ${item.presets.join(", ")}`);
    meta.push(...ignoredChips(item.ignored));
    if (meta.length) {
      const chips = dom("div", undefined, "plan-chips");
      for (const label of meta) chips.append(dom("span", label, "plan-chip"));
      node.append(chips);
    }

    if (item.facts?.length) {
      const block = dom("div", undefined, "plan-subblock");
      block.append(dom("span", "Facts (extracted from each file)", "plan-sublabel"));
      const chips = dom("div", undefined, "plan-chips");
      for (const fact of item.facts) chips.append(dom("span", factLabel(fact), "field-chip"));
      block.append(chips);
      for (const fact of item.facts) {
        for (const entry of expander.matchForFact(item.name, fact.name)) {
          block.append(expander.createWidget(entry, fact.field ?? fact.name));
        }
      }
      node.append(block);
    }

    const perFileRules = (item.rules ?? []).filter(rule => !rule.deferred);
    if (perFileRules.length) {
      const block = dom("div", undefined, "plan-subblock");
      block.append(dom("span", "Rules (checked per file)", "plan-sublabel"));
      for (const rule of perFileRules) {
        const ruleExp = expander.matchForRule(item.name, rule);
        block.append(renderRuleRow({ ...rule, detail: formatPerFileRuleDetail(rule) }, ruleExp, "where", expander));
      }
      node.append(block);
    }

    section.append(node);
  }
  container.append(section);
  return visible.length;
}

function renderCrossPlan(container, steps, stepNumber, expander, query) {
  const visible = steps.filter(item =>
    includesQuery(item, query) || expander.matchForCrossStep(item).some(entry => includesQuery(entry, query)));
  if (!visible.length) return 0;
  const labels = new Map(steps.map(item => [item.index, item.label]));
  const section = planSection(`${stepNumber}. Derive & compute (topological order)`, visible.length,
    "Runs after extraction so derived facts and cross-fact fields are ready for dependent rules.");
  const rail = dom("div", undefined, "plan-rail");
  for (const step of visible) {
    const node = dom("div", undefined, "plan-card plan-rail-node");
    const title = dom("div", undefined, "plan-title");
    title.append(dom("span", step.kind, "plan-badge"), dom("strong", `${step.index + 1}. ${step.label}`));
    node.append(title);
    const chips = [];
    if (step.on?.length) chips.push(`on (${step.on.join(", ")})`);
    if (step.maxDepth != null) chips.push(`max depth ${step.maxDepth}`);
    if (step.hasFilter) chips.push("filtered (where)");
    for (const dep of step.dependencies ?? []) {
      chips.push(`runs after step ${dep + 1}. ${labels.get(dep) ?? dep}`);
    }
    if (chips.length) {
      const list = dom("div", undefined, "plan-chips");
      for (const label of chips) list.append(dom("span", label, "plan-chip"));
      node.append(list);
    }
    if (step.reason) node.append(dom("p", `Why: ${step.reason}`, "plan-why"));
    for (const entry of expander.matchForCrossStep(step)) node.append(expander.createWidget(entry, "where"));
    rail.append(node);
  }
  section.append(rail);
  container.append(section);
  return visible.length;
}

function renderCrossRules(container, crossRules, stepNumber, expander, query) {
  const visible = crossRules.filter(item =>
    includesQuery(item.raw, query) || expander.matchForCrossRule(item).some(entry => includesQuery(entry, query)));
  if (!visible.length) return 0;
  const section = planSection(`${stepNumber}. Cross-file & cross-source rules`, visible.length,
    "Runs once all target files and derived facts are collected.");
  const card = dom("div", undefined, "plan-card");
  for (const rule of visible) {
    const ruleExp = expander.matchForCrossRule(rule);
    const scope = rule.kind === "require" || rule.kind === "forbid" ? "unless" : "where";
    card.append(renderRuleRow(rule, ruleExp, scope, expander));
  }
  section.append(card);
  container.append(section);
  return visible.length;
}

/** Renders the visual execution plan including pipeline stages, sources, facts, dependencies, and rationale. */
export function renderPlanResults(container, plan, context) {
  if (context.mode === "raw") {
    container.append(dom("pre", JSON.stringify(plan, null, 2), "json-output"));
    return;
  }
  const crossRules = collectCrossRules(plan);
  const expander = createPlanExpander(plan.defines ?? [], plan.expansions ?? []);
  if (!context.query) renderPipelineOverview(container, plan, crossRules, expander);
  let count = 0;
  count += renderImports(container, plan.imports ?? [], context.query);
  count += renderPlanDefinitions(container, plan.defines ?? [], expander, context.query);
  count += renderFileSets(container, plan.fileSets ?? [], context.query);
  count += renderPatterns(container, plan.patterns ?? [], context.query);
  count += renderSources(container, plan.sources ?? [], expander, context.query);
  let stepNumber = 2;
  if (plan.crossPlan?.length) {
    count += renderCrossPlan(container, plan.crossPlan, stepNumber, expander, context.query);
    stepNumber++;
  }
  if (crossRules.length) {
    count += renderCrossRules(container, crossRules, stepNumber, expander, context.query);
  }
  if (!count) emptyResults(container, "No matching plan entries", "Try clearing the search filter.", "⌕");
}
