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

function resultLocations(result, run) {
  if (result.locations !== undefined && !Array.isArray(result.locations)) {
    throw new Error("A result has an invalid locations array.");
  }
  return (result.locations ?? []).filter(location => record(location?.physicalLocation)).map(location => {
    const physical = location.physicalLocation;
    const region = physical.region ?? {};
    return { path: artifactUri(physical, run), line: position(region.startLine),
      column: position(region.startColumn), endLine: position(region.endLine), endColumn: position(region.endColumn) };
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
    locations: resultLocations(result, run), reports: [name] };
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
  return JSON.stringify([item.tool, item.rule, item.level, item.message, item.why, item.locations]);
}

/** Combines matching findings from the same tool and retains the names of their source reports. */
export function mergeReports(reports) {
  const unique = new Map();
  for (const report of reports) {
    for (const item of readSarif(report.sarif, report.name)) {
      const key = identity(item);
      const previous = unique.get(key);
      if (!previous) unique.set(key, item);
      else previous.reports = [...new Set([...previous.reports, ...item.reports])];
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

/** Filters findings by literal text, severity, and tool without mutating report data. */
export function filterFindings(findings, { query = "", level = "", tool = "" } = {}) {
  const search = query.trim().toLocaleLowerCase();
  return findings.filter(item => (!level || item.level === level) && (!tool || item.tool === tool)
    && [item.rule, item.message, item.why, item.tool, ...item.locations.map(location => location.path),
      ...item.reports].join("\n").toLocaleLowerCase().includes(search));
}

/** Encodes imported data so saving the dashboard cannot introduce an executable HTML element. */
export function serializeReports(reports) {
  return JSON.stringify(reports).replace(/[<>&\u2028\u2029]/g,
    character => `\\u${character.charCodeAt(0).toString(16).padStart(4, "0")}`);
}
