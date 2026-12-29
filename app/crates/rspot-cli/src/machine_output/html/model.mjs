// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Local SARIF normalization, deterministic finding merges, and dashboard queries. */
function record(value) {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function text(value, fallback = "") {
  return typeof value === "string" ? value : fallback;
}

function position(value) {
  return Number.isSafeInteger(value) && value > 0 ? value : null;
}

function artifactUri(location, run) {
  const artifact = location.artifactLocation ?? {};
  const indexed = run.artifacts?.[artifact.index]?.location ?? {};
  const uri = text(artifact.uri, text(indexed.uri));
  const baseId = artifact.uriBaseId ?? indexed.uriBaseId;
  const base = text(run.originalUriBaseIds?.[baseId]?.uri);
  let path = uri;
  if (base) {
    try { path = new URL(uri, base).href; } catch { path = base + uri; }
  }
  try { return decodeURIComponent(path); } catch { return path; }
}

function sourceSnippet(physical, run) {
  const region = physical.region ?? {};
  const context = physical.contextRegion;
  const source = typeof context?.snippet?.text === "string" ? context : region;
  if (typeof source.snippet?.text !== "string") return null;
  return { text: source.snippet.text, line: position(source.startLine), column: position(source.startColumn) ?? 1,
    exact: source === region,
    columnKind: run.columnKind === "unicodeCodePoints" ? "unicodeCodePoints" : "utf16CodeUnits" };
}

function resultLocations(result, run) {
  if (result.locations !== undefined && !Array.isArray(result.locations)) {
    throw new Error("A result has an invalid locations array.");
  }
  return (result.locations ?? []).filter(location => record(location?.physicalLocation)).map(location => {
    const physical = location.physicalLocation;
    const region = physical.region ?? {};
    const snippet = sourceSnippet(physical, run);
    return { path: artifactUri(physical, run), line: position(region.startLine),
      column: position(region.startColumn), endLine: position(region.endLine), endColumn: position(region.endColumn),
      ...(snippet ? { snippet } : {}) };
  });
}

function messageText(result, rule, driver) {
  if (!record(result.message)) throw new Error("A result is missing its message.");
  let message = text(result.message.text, text(result.message.markdown));
  if (!message && result.message.id) {
    const template = rule.messageStrings?.[result.message.id] ?? driver.globalMessageStrings?.[result.message.id];
    message = text(template?.text, text(template?.markdown));
    message = message.replace(/\{(\d+)\}/g, (match, index) => text(result.message.arguments?.[index], match));
  }
  if (!message) throw new Error("A result has no readable message.");
  return message;
}

function findingTags(rule, result) {
  const values = [rule.properties?.tags, result.properties?.tags]
    .flatMap(list => Array.isArray(list) ? list : [])
    .filter(value => typeof value === "string" && value.trim().length > 0);
  return [...new Set(values)];
}

function finding(result, run, name) {
  if (!record(result)) throw new Error("A run contains an invalid result.");
  const driver = run.tool.driver;
  const ruleIndex = result.ruleIndex ?? result.rule?.index;
  const rules = driver.rules ?? [];
  const ruleId = text(result.ruleId, text(result.rule?.id));
  const rule = rules[ruleIndex] ?? rules.find(item => item?.id === ruleId) ?? {};
  let level = result.level ?? rule.defaultConfiguration?.level ?? "warning";
  if (!["error", "warning", "note", "none"].includes(level)) throw new Error("A result has an invalid level.");
  if (level === "none") level = "note";
  return { tool: driver.name, rule: ruleId || text(rule.id, "Unspecified rule"), level,
    message: messageText(result, rule, driver), why: text(result.properties?.why),
    fixAvailable: Array.isArray(result.fixes) && result.fixes.length > 0,
    tags: findingTags(rule, result), locations: resultLocations(result, run), reports: [name] };
}

/** Reads SARIF 2.1.0 runs, retaining tool identity and all physical result locations. */
export function readSarif(sarif, name) {
  if (!record(sarif) || sarif.version !== "2.1.0" || !Array.isArray(sarif.runs)) {
    throw new Error("Expected a SARIF 2.1.0 report with a runs array.");
  }
  return sarif.runs.flatMap(run => {
    if (!record(run) || !record(run.tool?.driver) || !text(run.tool.driver.name)) {
      throw new Error("Each SARIF run must identify its tool driver.");
    }
    if (run.results !== undefined && !Array.isArray(run.results)) {
      throw new Error("A run has an invalid results array.");
    }
    if (run.tool.driver.rules !== undefined && !Array.isArray(run.tool.driver.rules)) {
      throw new Error("A tool has an invalid rules array.");
    }
    return (run.results ?? []).map(result => finding(result, run, name));
  });
}

function identity(item) {
  const locations = item.locations.map(location =>
    [location.path, location.line, location.column, location.endLine, location.endColumn]);
  return JSON.stringify([item.tool, item.rule, item.level, item.message, item.why, locations]);
}

function mergeFinding(previous, incoming) {
  previous.reports = [...new Set([...previous.reports, ...incoming.reports])];
  previous.tags = [...new Set([...previous.tags, ...incoming.tags])];
  previous.fixAvailable = previous.fixAvailable || incoming.fixAvailable;
  previous.locations = previous.locations.map((location, index) => {
    const snippet = incoming.locations[index].snippet;
    return snippet && (!location.snippet || snippet.text.length > location.snippet.text.length)
      ? { ...location, snippet } : location;
  });
}

/** Combines matching findings from the same tool and retains the names of their source reports. */
export function mergeReports(reports) {
  const unique = new Map();
  for (const report of reports) {
    for (const item of readSarif(report.sarif, report.name)) {
      const key = identity(item);
      const previous = unique.get(key);
      if (!previous) unique.set(key, item);
      else mergeFinding(previous, item);
    }
  }
  const rank = { error: 0, warning: 1, note: 2 };
  return [...unique.values()].sort((a, b) => rank[a.level] - rank[b.level]
    || (a.locations[0]?.path ?? "").localeCompare(b.locations[0]?.path ?? "")
    || (a.locations[0]?.line ?? 0) - (b.locations[0]?.line ?? 0) || a.rule.localeCompare(b.rule));
}

/** Returns severity totals and the number of distinct reported file paths. */
export function summarize(findings) {
  const counts = { errors: 0, warnings: 0, notes: 0, files: 0 };
  const paths = new Set();
  const key = { error: "errors", warning: "warnings", note: "notes" };
  for (const item of findings) {
    counts[key[item.level]]++;
    for (const location of item.locations) if (location.path) paths.add(location.path);
  }
  counts.files = paths.size;
  return counts;
}

function selectionSet(values) {
  return new Set(values instanceof Set ? values : values ?? []);
}

/** Filters findings by literal text, severities, tools, and tags without mutating report data. */
export function filterFindings(findings, { query = "", levels = [], tools = [], tags = [] } = {}) {
  const search = query.trim().toLocaleLowerCase();
  const selectedLevels = selectionSet(levels);
  const selectedTools = selectionSet(tools);
  const selectedTags = selectionSet(tags);
  return findings.filter(item =>
    (!selectedLevels.size || selectedLevels.has(item.level))
    && (!selectedTools.size || selectedTools.has(item.tool))
    && (!selectedTags.size || item.tags.some(tag => selectedTags.has(tag)))
    && [item.rule, item.message, item.why, item.tool, ...item.tags,
      ...item.locations.map(location => location.path), ...item.reports].join("\n").toLocaleLowerCase()
      .includes(search));
}

/** Returns sorted facet values paired with their finding counts across the full collection. */
export function facetCounts(findings) {
  const levels = { error: 0, warning: 0, note: 0 };
  const tools = new Map();
  const tags = new Map();
  for (const item of findings) {
    levels[item.level]++;
    tools.set(item.tool, (tools.get(item.tool) ?? 0) + 1);
    for (const tag of item.tags) tags.set(tag, (tags.get(tag) ?? 0) + 1);
  }
  const sorted = map => [...map.entries()].sort((a, b) => a[0].localeCompare(b[0]))
    .map(([value, count]) => ({ value, count }));
  return {
    levels: [
      { value: "error", label: "Errors", count: levels.error },
      { value: "warning", label: "Warnings", count: levels.warning },
      { value: "note", label: "Notes", count: levels.note },
    ],
    tools: sorted(tools),
    tags: sorted(tags),
  };
}

/** Groups filtered findings by tool/rule or primary file, retaining their order inside each group. */
export function groupFindings(findings, mode = "") {
  if (!findings.length) return [];
  if (mode !== "diagnostic" && mode !== "file") return [{ label: "", findings }];
  const groups = new Map();
  for (const item of findings) {
    const path = item.locations[0]?.path || null;
    const key = mode === "file" ? JSON.stringify(path) : JSON.stringify([item.tool, item.rule]);
    const fallback = item.tool === "rSpot" ? "Repository" : "No physical location";
    const label = mode === "file" ? path ?? fallback : `${item.rule} · ${item.tool}`;
    if (!groups.has(key)) groups.set(key, { label, findings: [] });
    groups.get(key).findings.push(item);
  }
  return [...groups.values()].sort((a, b) => a.label.localeCompare(b.label));
}

/** Returns a playground bundle scoped to one finding when available, or null if absent. */
export function scopedPlaygroundBundle(rules, item) {
  const bundle = item?.tool === "rSpot" ? rules?.[item.rule] : null;
  if (!bundle) return null;
  const targetPath = item.locations?.[0]?.path;
  if (!targetPath) return bundle;
  const match = bundle.files?.find(entry => entry.path === targetPath);
  if (!match) return bundle.crossFile ? bundle : null;
  if (bundle.crossFile) {
    return { ...bundle, files: [match, ...bundle.files.filter(entry => entry !== match)] };
  }
  return { ...bundle, files: [match], omitted: 0 };
}

/** Encodes imported data so saving the dashboard cannot introduce an executable HTML element. */
export function serializeReports(reports) {
  return JSON.stringify(reports).replace(/[<>&\u2028\u2029]/g,
    character => `\\u${character.charCodeAt(0).toString(16).padStart(4, "0")}`);
}
