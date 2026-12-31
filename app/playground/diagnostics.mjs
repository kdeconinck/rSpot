// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Diagnostic cards with real source previews, explanations, severity filters, and editor navigation. */
import { dom, emptyResults, includesQuery, spanLink } from "./render.mjs";
import { selectionOffsets } from "./editor.mjs";

function preview(file, span) {
  const [start, end] = selectionOffsets(file.text, span);
  const lineStart = file.text.lastIndexOf("\n", Math.max(0, start - 1)) + 1;
  const newline = file.text.indexOf("\n", start);
  const lineEnd = newline < 0 ? file.text.length : newline;
  const node = dom("code", undefined, "code-preview");
  node.append(document.createTextNode(file.text.slice(lineStart, start)));
  node.append(dom("mark", file.text.slice(start, Math.min(end, lineEnd)) || " "));
  node.append(document.createTextNode(file.text.slice(Math.min(end, lineEnd), lineEnd)));
  return node;
}

function diagnosticCard(item, context, options = {}) {
  const card = dom("article", undefined, "diagnostic");
  const severity = ["error", "warn", "info"].includes(item.severity) ? item.severity : "error";
  const symbol = severity === "error" ? "×" : severity === "warn" ? "!" : "i";
  const icon = dom("span", symbol, `severity-icon severity-${severity}`);
  icon.setAttribute("aria-label", severity);
  const content = dom("div", undefined, "diagnostic-body");
  content.append(dom("p", item.message, "diagnostic-message"));
  const meta = dom("div", undefined, "diagnostic-meta");
  meta.append(dom("span", "ID:", "diagnostic-field-label"), dom("span", item.ruleId, "rule-id"));
  if (item.fix) {
    if (!options.suppressed && typeof context.applyFix === "function") {
      const button = dom("button", "Apply fix", "fix-action");
      button.type = "button";
      button.title = `Apply auto-fix for ${item.ruleId}`;
      button.addEventListener("click", () => context.applyFix(item));
      meta.append(button);
    } else {
      meta.append(dom("span", "fix available", "fix-pill"));
    }
  }
  content.append(meta);
  if (item.why) {
    const why = dom("p", undefined, "diagnostic-why");
    why.append(dom("span", "Why? ", "diagnostic-field-label"), document.createTextNode(item.why));
    content.append(why);
  }
  const position = item.startLine ? `${item.startLine}:${item.startColumn}`
    : item.span ? `${item.span.start}..${item.span.end}` : "";
  const label = `${item.path ?? "Workspace"}${position ? `:${position}` : ""}`;
  const pathRow = dom("div", undefined, "diagnostic-field");
  pathRow.append(
    dom("span", "Path:", "diagnostic-field-label"),
    item.span ? spanLink(label, item, context, "diagnostic-location") : dom("span", label, "diagnostic-location"),
  );
  content.append(pathRow);
  const file = item.kind === "definition" ? context.definitions?.find(file => file.path === item.path)
    ?? { text: context.definition }
    : context.files.find(file => file.path === item.path);
  if (file && item.span) content.append(preview(file, item.span));
  const tags = item.tags ?? context.ruleTags?.get(item.ruleId) ?? [];
  if (tags.length) {
    const tagRow = dom("div", undefined, "diagnostic-tags");
    tagRow.append(dom("span", "Tags:", "diagnostic-tags-label"));
    for (const tag of tags) tagRow.append(dom("span", tag, "diagnostic-tag"));
    content.append(tagRow);
  }
  card.append(icon, content, dom("span", severity === "warn" ? "warning" : severity, "diagnostic-level"));
  return card;
}

/** Renders findings while keeping severity and text filtering independent of the engine result. */
export function renderDiagnostics(container, items, context) {
  const priority = { error: 0, warn: 1, info: 2 };
  const visible = items.filter(item => (context.severity === "all" || context.severity === item.severity)
    && includesQuery(item, context.query)).sort((a, b) => priority[a.severity] - priority[b.severity]);
  if (!visible.length && !(context.showSuppressed && context.suppressed?.length)) {
    emptyResults(container, items.length ? "No matching diagnostics" : "All clear. Your conventions hold.",
      items.length ? "Adjust the severity or search filter to see more results."
        : "Try changing the source or adding a rule to explore the analysis.");
  }
  for (const item of visible) container.append(diagnosticCard(item, context));
  if (context.showSuppressed && context.suppressed?.length) {
    const filtered = context.suppressed.filter(entry => includesQuery(entry, context.query));
    if (filtered.length) {
      const heading = dom("div", undefined, "plan-heading suppressed-heading");
      heading.append(dom("h3", "Suppressed by spot:ignore"), dom("span", String(filtered.length), "count"));
      container.append(heading);
      for (const entry of filtered) {
        const card = diagnosticCard(entry.diagnostic, context, { suppressed: true });
        card.className += " suppressed";
        const note = entry.reason ? `suppressed: ${entry.reason}` : `suppressed at line ${entry.directiveLine}`;
        const whyNode = card.querySelector(".diagnostic-why");
        const noteNode = dom("p", note, "diagnostic-why");
        if (whyNode) whyNode.replaceWith(noteNode);
        else card.children[1].append(noteNode);
        container.append(card);
      }
    }
  }
}

/** Renders compile and evaluation failures with navigation to the definition or the affected source. */
export function renderErrors(container, errors, context) {
  for (const error of errors) {
    const item = { ...error, severity: "error", ruleId: error.subject ?? `${error.kind} error` };
    if (item.kind === "definition") item.path ??= "rules.rspot";
    container.append(diagnosticCard(item, context));
  }
}
