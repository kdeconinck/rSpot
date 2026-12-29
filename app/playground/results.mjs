// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Purpose-built token, match, fact, and inline-test views retaining inspectable engine details. */
import { dom, emptyResults, includesQuery, resultTable, spanLink, spanText } from "./render.mjs";
import { renderFactCards } from "./facts.mjs";

const byteRange = span => `${span.start}..${span.end}`;

function tokenResults(container, data, context) {
  const definitions = new Map(data.definitions.map(item => [item.id, item.pattern]));
  const rows = data.tokens.map(item => ({ ...item, pattern: definitions.get(item.id) }));
  rows.push(...data.unknown.map(span => ({ span, pattern: "Unknown", text: spanText(context.file, span) })));
  if (context.showIgnored && data.ignored?.length) {
    rows.push(...data.ignored.map(item => ({ span: item.span, pattern: `Ignored ${item.kind}`, text: item.text })));
  }
  rows.sort((a, b) => a.span.start - b.span.start);
  const visible = rows.filter(row => includesQuery(row, context.query));
  if (!visible.length) return 0;
  container.append(resultTable(["TOKEN", "VALUE", "BYTE SPAN"], visible.map(row => [
    row.pattern, dom("code", row.text),
    spanLink(byteRange(row.span), { path: context.file.path, span: row.span }, context),
  ])));
  return visible.length;
}

function matchLeaf(label, value, target, context) {
  const line = dom("div", undefined, "tree-leaf");
  line.append(dom("span", label, "tree-label"), dom("span", value, "tree-value"));
  if (target?.span) line.append(spanLink(byteRange(target.span), target, context));
  if (label.startsWith("capture")) line.className += " capture";
  if (label.startsWith("skip")) line.className += " skip";
  return line;
}

function matchResults(container, data, context) {
  const matches = data.matches.filter(item => includesQuery({ ...item,
    text: spanText(context.file, item.span) }, context.query));
  for (const match of matches) {
    const node = dom("details", undefined, "match-tree");
    node.open = true;
    const tags = [];
    if (match.isInner) tags.push("inner");
    if (match.wherePassed === true) tags.push("where: pass");
    if (match.wherePassed === false) tags.push("where: fail");
    const suffix = tags.length ? `  [${tags.join(", ")}]` : "";
    const summary = dom("summary", `${match.ruleId}  ·  ${byteRange(match.span)}${suffix}`);
    summary.append(spanLink("↗", { path: context.file.path, span: match.span }, context));
    node.append(summary);
    const children = dom("div", undefined, "tree-children");
    const target = span => ({ path: context.file.path, span });
    if (match.reportCapture) {
      children.append(matchLeaf(`report ${match.reportCapture}`, `outer ${byteRange(match.outerSpan)}`,
        target(match.outerSpan), context));
    }
    children.append(dom("p", "Named captures", "tree-section"));
    for (const [name, span] of Object.entries(match.captures)) {
      children.append(matchLeaf(`capture ${name}`, spanText(context.file, span), target(span), context));
    }
    children.append(dom("p", "Matched token sequence", "tree-section"));
    for (const step of match.steps) {
      const label = step.kind === "skip" ? `skip ${step.tokenCount} token(s)` : `token #${step.id}`;
      children.append(matchLeaf(label, spanText(context.file, step.span), target(step.span), context));
    }
    node.append(children);
    container.append(node);
  }
  const factMatches = (data.factMatches ?? []).filter(item => includesQuery({ ...item,
    text: spanText(context.file, item.span) }, context.query));
  for (const match of factMatches) {
    const node = dom("details", undefined, "match-tree");
    node.open = true;
    const tag = match.isInner ? "  [inner]" : "";
    const summary = dom("summary", `fact ${match.factName}  ·  ${byteRange(match.span)}${tag}`);
    summary.append(spanLink("↗", { path: context.file.path, span: match.span }, context));
    node.append(summary);
    const children = dom("div", undefined, "tree-children");
    const target = span => ({ path: context.file.path, span });
    children.append(dom("p", "Named captures", "tree-section"));
    for (const [name, span] of Object.entries(match.captures)) {
      children.append(matchLeaf(`capture ${name}`, spanText(context.file, span), target(span), context));
    }
    children.append(dom("p", "Matched token sequence", "tree-section"));
    for (const step of match.steps) {
      const label = step.kind === "skip" ? `skip ${step.tokenCount} token(s)` : `token #${step.id}`;
      children.append(matchLeaf(label, spanText(context.file, step.span), target(step.span), context));
    }
    node.append(children);
    container.append(node);
  }
  return matches.length + factMatches.length;
}

/** Renders one or more matching source plans using the active file and engine byte spans. */
export function renderDebugResults(container, operation, plans, context) {
  let count = 0;
  for (const { source, data } of plans) {
    const group = dom("div", undefined, "source-group");
    group.append(dom("strong", source), dom("span", `source · ${context.file.path}`));
    container.append(group);
    if (context.mode === "raw" && ["parse", "inspect"].includes(operation)) {
      const records = Array.isArray(data) ? data.filter(item => includesQuery(item, context.query)) : data;
      container.append(dom("pre", JSON.stringify(records, null, 2), "json-output"));
      count++;
      continue;
    }
    if (operation === "tokenize") count += tokenResults(container, data, context);
    if (operation === "parse") count += matchResults(container, data, context);
    if (operation === "inspect") count += renderFactCards(container, data, context);
  }
  if (!count) emptyResults(container, context.query ? "No matching results" : "Nothing matched in this file",
    context.query ? "Try a different search term." : "Check the active file, source globs, and patterns.", "⌕");
}

/** Displays inline tests with readable pass/fail states and complete failure explanations. */
export function renderTestResults(container, items, context) {
  const visible = items.filter(item => includesQuery(item, context.query));
  for (const item of visible) {
    const row = dom("div", undefined, "test-result");
    row.append(dom("span", item.passed ? "PASS" : "FAIL", `badge ${item.passed ? "passed" : "failed"}`));
    const content = dom("div");
    content.append(dom("p", item.name));
    if (item.failure) content.append(dom("pre", item.failure));
    row.append(content);
    container.append(row);
  }
  if (!visible.length) emptyResults(container, items.length ? "No matching tests" : "Your rules deserve tests.",
    items.length ? "Try a different search term." : 'Add a test "name" block to your definition to get started.', "✓");
}
