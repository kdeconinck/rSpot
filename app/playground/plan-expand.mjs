// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Interactive step-by-step define expansion explorer for the playground Plan tab. */
import { dom } from "./render.mjs";

const MAX_EXPAND_DEPTH = 16;

function isIdentStart(ch) {
  return (ch >= "a" && ch <= "z") || (ch >= "A" && ch <= "Z") || ch === "_";
}

function isIdentChar(ch) {
  return isIdentStart(ch) || (ch >= "0" && ch <= "9");
}

function skipStringLiteral(source, start) {
  let index = start + 1;
  while (index < source.length) {
    const ch = source[index];
    if (ch === "\\") { index += 2; continue; }
    if (ch === '"') return index + 1;
    index++;
  }
  return source.length;
}

function findMatchingParen(source, openIndex) {
  let depth = 1;
  let index = openIndex + 1;
  while (index < source.length) {
    const ch = source[index];
    if (ch === '"') { index = skipStringLiteral(source, index); continue; }
    if (ch === "(") depth++;
    else if (ch === ")") {
      depth--;
      if (depth === 0) return index;
    }
    index++;
  }
  return -1;
}

function splitTopLevelArgs(argText) {
  if (!argText.trim()) return [];
  const args = [];
  let depth = 0;
  let start = 0;
  for (let index = 0; index < argText.length; index++) {
    const ch = argText[index];
    if (ch === '"') { index = skipStringLiteral(argText, index) - 1; continue; }
    if (ch === "(") depth++;
    else if (ch === ")") depth--;
    else if (ch === "," && depth === 0) {
      args.push(argText.slice(start, index).trim());
      start = index + 1;
    }
  }
  args.push(argText.slice(start).trim());
  return args;
}

function prevNonSpace(source, index) {
  for (let i = index - 1; i >= 0; i--) {
    if (!/\s/u.test(source[i])) return source[i];
  }
  return "";
}

function nextNonSpace(source, index) {
  for (let i = index; i < source.length; i++) {
    if (!/\s/u.test(source[i])) return source[i];
  }
  return "";
}

function hasTopLevelBinaryOp(source) {
  let depth = 0;
  for (let i = 0; i < source.length; i++) {
    const ch = source[i];
    if (ch === '"') { i = skipStringLiteral(source, i) - 1; continue; }
    if (ch === "(") { depth++; continue; }
    if (ch === ")") { depth--; continue; }
    if (depth !== 0) continue;
    const two = source.slice(i, i + 2);
    if (["||", "&&", "==", "!=", "<=", ">="].includes(two)) return true;
    if (["<", ">", "+", "-"].includes(ch)) return true;
    if (isIdentStart(ch)) {
      let end = i + 1;
      while (end < source.length && isIdentChar(source[end])) end++;
      const word = source.slice(i, end);
      if (word === "in" || word === "not") return true;
      i = end - 1;
    }
  }
  return false;
}

function needsParensAround(body, before, after) {
  if (!hasTopLevelBinaryOp(body)) return false;
  if (before === "!" || after === ".") return true;
  return ["=", "<", ">", "+", "-", "&", "|"].includes(before) || ["=", "<", ">", "+", "-", "&", "|"].includes(after);
}

/** Finds top-level calls to known `define` helpers outside strings and method receivers. */
function findDefineCalls(source, defMap) {
  const calls = [];
  for (let i = 0; i < source.length; i++) {
    const ch = source[i];
    if (ch === '"') { i = skipStringLiteral(source, i) - 1; continue; }
    if (!isIdentStart(ch)) continue;
    const start = i;
    let end = i + 1;
    while (end < source.length && isIdentChar(source[end])) end++;
    const name = source.slice(start, end);
    const before = prevNonSpace(source, start);
    if (before === "." || !defMap.has(name)) { i = end - 1; continue; }
    let open = end;
    while (open < source.length && /\s/u.test(source[open])) open++;
    if (source[open] !== "(") { i = end - 1; continue; }
    const close = findMatchingParen(source, open);
    if (close === -1) { i = end - 1; continue; }
    const def = defMap.get(name);
    const args = splitTopLevelArgs(source.slice(open + 1, close));
    if (args.length !== (def.params?.length ?? 0)) { i = end - 1; continue; }
    calls.push({
      start, end: close + 1, name, args, def,
      text: source.slice(start, close + 1),
      before, after: nextNonSpace(source, close + 1),
    });
    i = close;
  }
  return calls;
}

function substituteParams(def, args) {
  const bindings = new Map((def.params ?? []).map((param, idx) => [param, args[idx]]));
  const body = def.body ?? "";
  let out = "";
  for (let i = 0; i < body.length; i++) {
    const ch = body[i];
    if (ch === '"') {
      const end = skipStringLiteral(body, i);
      out += body.slice(i, end);
      i = end - 1;
      continue;
    }
    if (!isIdentStart(ch)) { out += ch; continue; }
    let end = i + 1;
    while (end < body.length && isIdentChar(body[end])) end++;
    const word = body.slice(i, end);
    const before = prevNonSpace(body, i);
    const after = nextNonSpace(body, end);
    if (before !== "." && bindings.has(word)) {
      const arg = bindings.get(word);
      out += after === "." && hasTopLevelBinaryOp(arg) ? `(${arg})` : arg;
    } else {
      out += word;
    }
    i = end - 1;
  }
  return out;
}

function expandCallBody(call) {
  const raw = substituteParams(call.def, call.args);
  return needsParensAround(raw, call.before, call.after) ? `(${raw})` : raw;
}

function countAllCalls(source, defMap, depth = 0) {
  if (depth >= MAX_EXPAND_DEPTH) return 0;
  const calls = findDefineCalls(source, defMap);
  let total = calls.length;
  for (const call of calls) total += countAllCalls(expandCallBody(call), defMap, depth + 1);
  return total;
}

function createCallNode(call, state, path, defMap, rerender, depth) {
  const isExpanded = state.has(path);
  if (!isExpanded) {
    const button = dom("button", call.text, "plan-call-chip");
    button.type = "button";
    const sig = `${call.def.name}(${(call.def.params ?? []).join(", ")}) = ${call.def.body}`;
    button.title = `Click to expand: ${sig}`;
    button.setAttribute("aria-expanded", "false");
    button.addEventListener("click", () => {
      state.add(path);
      rerender();
    });
    return button;
  }
  const body = expandCallBody(call);
  const wrap = dom("span", undefined, "plan-call-expanded");
  const inner = dom("span", undefined, "plan-call-body");
  appendExprNodes(inner, body, state, path, defMap, rerender, depth + 1);
  const toggle = dom("button", "↩", "plan-call-collapse");
  toggle.type = "button";
  toggle.title = `Click to collapse ${call.name}(...)`;
  toggle.setAttribute("aria-expanded", "true");
  toggle.setAttribute("aria-label", `Collapse ${call.name}`);
  toggle.addEventListener("click", () => {
    for (const key of [...state]) {
      if (key === path || key.startsWith(`${path}.`)) state.delete(key);
    }
    rerender();
  });
  wrap.append(inner, toggle);
  return wrap;
}

function appendExprNodes(container, source, state, prefix, defMap, rerender, depth = 0) {
  if (depth >= MAX_EXPAND_DEPTH) {
    container.append(document.createTextNode(source));
    return;
  }
  const calls = findDefineCalls(source, defMap);
  if (!calls.length) {
    container.append(document.createTextNode(source));
    return;
  }
  let cursor = 0;
  for (const [index, call] of calls.entries()) {
    if (call.start > cursor) container.append(document.createTextNode(source.slice(cursor, call.start)));
    const path = prefix ? `${prefix}.${index}` : String(index);
    container.append(createCallNode(call, state, path, defMap, rerender, depth));
    cursor = call.end;
  }
  if (cursor < source.length) container.append(document.createTextNode(source.slice(cursor)));
}

function collectAllPaths(source, defMap, prefix, out, depth = 0) {
  if (depth >= MAX_EXPAND_DEPTH) return;
  const calls = findDefineCalls(source, defMap);
  for (const [index, call] of calls.entries()) {
    const path = prefix ? `${prefix}.${index}` : String(index);
    out.push(path);
    collectAllPaths(expandCallBody(call), defMap, path, out, depth + 1);
  }
}

/** Coordinates per-site and global expand/collapse state across all `define` call sites in a plan. */
export function createPlanExpander(defines, expansions) {
  const defMap = new Map((defines ?? []).map(def => [def.name, def]));
  const entries = expansions ?? [];
  const widgets = [];
  const listeners = [];

  const isAllExpanded = () => widgets.length > 0 && widgets.every(widget => widget.isFullyExpanded());
  const isAnyExpanded = () => widgets.some(widget => widget.expandedCount() > 0);
  const notify = () => { for (const fn of listeners) fn({ all: isAllExpanded(), any: isAnyExpanded() }); };

  const matchForFact = (sourceName, factName) =>
    entries.filter(item => item.kind === "fact" && item.source === sourceName && item.owner === factName);
  const matchForRule = (sourceName, rule) => {
    if (rule.kind === "forbid") {
      return entries.filter(item => item.kind === "forbid" && item.source === sourceName && item.owner === rule.id);
    }
    if (rule.kind === "for each") {
      return entries.filter(item => item.kind === "fact_rule" && item.source === sourceName && item.owner === rule.id);
    }
    return [];
  };
  const matchForCrossStep = step => {
    if (step.kind === "computed") {
      const parts = String(step.label ?? "").split(".");
      if (parts.length < 3) return [];
      const [sourceName, factName, field] = parts;
      return entries.filter(item =>
        item.kind === "fact" && item.source === sourceName && item.owner === factName && item.field === field);
    }
    const owner = String(step.label ?? "").split(" ")[0];
    return entries.filter(item => item.kind === "derive" && item.owner === owner);
  };
  const matchForCrossRule = rule => {
    if (rule.kind === "require" || rule.kind === "forbid") {
      return entries.filter(item => item.kind === "join" && item.owner === rule.id);
    }
    if (rule.kind === "group") return entries.filter(item => item.kind === "group" && item.owner === rule.id);
    if (rule.kind === "for each") return entries.filter(item => item.kind === "query" && item.owner === rule.id);
    return [];
  };

  function createWidget(entry, scopeLabel) {
    const original = entry.originalPretty ?? entry.original ?? "";
    const state = new Set();
    const allPaths = [];
    collectAllPaths(original, defMap, "", allPaths);
    const totalCalls = allPaths.length;

    const root = dom("div", undefined, "plan-exp");
    const bar = dom("div", undefined, "plan-exp-bar");
    const label = entry.field ? `${entry.field} =` : scopeLabel;
    bar.append(dom("span", label, "plan-exp-scope"));
    const status = dom("span", undefined, "plan-exp-status");
    const action = dom("button", undefined, "plan-exp-toggle");
    action.type = "button";
    const right = dom("div", undefined, "plan-exp-actions");
    right.append(status, action);
    bar.append(right);
    const code = dom("pre", undefined, "plan-exp-code");
    root.append(bar, code);

    const setExpanded = expanded => {
      state.clear();
      if (expanded) for (const path of allPaths) state.add(path);
      render(false);
    };

    const render = (shouldNotify = true) => {
      code.replaceChildren();
      appendExprNodes(code, original, state, "", defMap, () => render(true));
      const count = state.size;
      const fully = totalCalls > 0 && count >= totalCalls;
      if (totalCalls === 0) {
        status.textContent = "expanded";
        action.hidden = true;
      } else if (fully) {
        status.textContent = `${totalCalls}/${totalCalls} expanded`;
        action.textContent = "Collapse";
        action.hidden = false;
      } else if (count > 0) {
        status.textContent = `${count}/${totalCalls} expanded`;
        action.textContent = "Expand all";
        action.hidden = false;
      } else {
        status.textContent = `${totalCalls} ${totalCalls === 1 ? "call" : "calls"}`;
        action.textContent = "Expand all";
        action.hidden = false;
      }
      if (shouldNotify) notify();
    };

    action.addEventListener("click", () => setExpanded(!(totalCalls > 0 && state.size >= totalCalls)));
    render(false);

    widgets.push({
      isFullyExpanded: () => totalCalls > 0 && state.size >= totalCalls,
      expandedCount: () => state.size,
      setExpanded,
    });
    return root;
  }

  return {
    totalSites: entries.length,
    totalCallsForDefine(name) {
      let count = 0;
      for (const entry of entries) {
        const text = entry.original ?? "";
        const calls = findDefineCalls(text, defMap);
        count += calls.filter(call => call.name === name).length;
      }
      return count;
    },
    hasInteractiveCalls: () => entries.some(entry => countAllCalls(entry.original ?? "", defMap) > 0),
    matchForFact,
    matchForRule,
    matchForCrossStep,
    matchForCrossRule,
    createWidget,
    setAll(expanded) {
      for (const widget of widgets) widget.setExpanded(expanded);
      notify();
    },
    onChange(fn) {
      listeners.push(fn);
      fn({ all: isAllExpanded(), any: isAnyExpanded() });
    },
  };
}
