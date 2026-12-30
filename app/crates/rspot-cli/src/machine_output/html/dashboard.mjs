// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Dashboard interactions; report text is always rendered as text, never interpreted as markup. */
const byId = id => document.getElementById(id);
const pageSize = 50;
let reports = JSON.parse(byId("report-data").textContent);
const playground = JSON.parse(byId("playground-data")?.textContent || '{"rules":{},"blobs":[]}');
let findings = mergeReports(reports);
let page = 0;
const selectedLevels = new Set();
const selectedTools = new Set();
const selectedTags = new Set();
const collapsedGroups = new Set();

function element(tag, className = "", value = "") {
  const node = document.createElement(tag);
  node.className = className;
  node.textContent = value;
  return node;
}

function locationLabel(location) {
  const position = [location.line, location.column].filter(value => value !== null).join(":");
  return `${location.path || "Unknown file"}${position ? `:${position}` : ""}`;
}

function sourcePreview(location) {
  const preview = element("pre", "source-snippet");
  preview.setAttribute("aria-label", "Source snippet");
  const code = element("code");
  for (const line of snippetLines(location)) {
    const row = element("span", "snippet-line");
    const number = element("span", "snippet-number", line.number === null ? "—" : String(line.number));
    number.setAttribute("aria-hidden", "true");
    const source = element("span", "snippet-code", line.before);
    if (line.highlight || line.insertion) {
      source.append(element("mark", line.insertion ? "snippet-insertion" : "", line.highlight));
    }
    source.append(document.createTextNode(line.after));
    row.append(number, source);
    code.append(row);
  }
  preview.append(code);
  return preview;
}

function copyLocationButton(label) {
  const button = element("button", "copy-loc", "Copy path");
  button.type = "button";
  button.setAttribute("aria-label", `Copy ${label}`);
  button.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(label);
      button.textContent = "Copied ✓";
      setTimeout(() => { button.textContent = "Copy path"; }, 1400);
    } catch {
      button.textContent = "Unavailable";
    }
  });
  return button;
}

function downloadBundle(bundle, filename, label) {
  try {
    const zip = buildPlaygroundZip(bundle, playground.blobs ?? []);
    const blob = new Blob([zip], { type: "application/zip" });
    const url = URL.createObjectURL(blob);
    const link = element("a");
    link.href = url;
    link.download = filename;
    document.body.append(link);
    link.click();
    link.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    const note = bundle.omitted
      ? ` (${bundle.omitted} additional file(s) omitted due to playground ZIP limits.)`
      : "";
    byId("status").className = "";
    byId("status").textContent = `Exported ${label} for playground.${note}`;
  } catch (error) {
    byId("status").className = "error";
    byId("status").textContent = `Export failed. ${error.message}`;
  }
}

function safeName(value) {
  return value.replace(/[^a-zA-Z0-9._-]+/g, "-").replace(/^-+|-+$/g, "") || "rule";
}

function exportButton(label, ariaLabel, onExport) {
  const button = element("button", "export-button", label);
  button.type = "button";
  button.setAttribute("aria-label", ariaLabel);
  button.addEventListener("click", event => {
    event.preventDefault();
    event.stopPropagation();
    onExport();
  });
  return button;
}

function exportRuleButton(ruleId) {
  const bundle = playground.rules?.[ruleId];
  return exportButton("Export rule", `Export ${ruleId} for playground`,
    () => downloadBundle(bundle, `rspot-${safeName(ruleId)}-playground.zip`, ruleId));
}

function exportFindingButton(item, bundle) {
  const path = item.locations?.[0]?.path ?? "";
  const filePart = path ? path.split("/").at(-1) : "";
  const filename = filePart
    ? `rspot-${safeName(item.rule)}-${safeName(filePart)}-playground.zip`
    : `rspot-${safeName(item.rule)}-playground.zip`;
  const label = path ? `${item.rule} (${path})` : item.rule;
  const aria = path
    ? `Export ${item.rule} for ${path} for playground`
    : `Export ${item.rule} for playground`;
  return exportButton("Export for playground", aria, () => downloadBundle(bundle, filename, label));
}

function findingCard(item) {
  const card = element("details", `finding ${item.level}`);
  const summary = element("summary");
  const heading = element("span", "finding-heading");
  heading.append(element("span", `badge ${item.level}`, item.level === "note" ? "note" : item.level),
    element("code", "rule", item.rule));
  if (item.fixAvailable) heading.append(element("span", "fix-pill", "fix available"));
  heading.append(element("span", "finding-message", item.message));
  const meta = element("span", "finding-meta");
  const fallback = item.tool === "rSpot" ? "Repository" : "No physical location";
  meta.append(element("code", "path", item.locations[0] ? locationLabel(item.locations[0]) : fallback),
    element("span", "tool-name", item.tool));
  summary.append(heading, meta);
  if (item.tags.length) {
    const tags = element("span", "tags");
    tags.setAttribute("aria-label", "Tags");
    for (const tag of item.tags) tags.append(element("span", "tag", tag));
    summary.append(tags);
  }
  card.append(summary);
  const detail = element("div", "finding-detail");
  detail.append(element("p", "full-message", item.message));
  if (item.why) detail.append(element("p", "explanation", item.why));
  for (const [index, location] of item.locations.entries()) {
    if (index > 0) {
      const label = locationLabel(location);
      const row = element("div", "location-row");
      row.append(element("code", "location", label), copyLocationButton(label));
      detail.append(row);
    }
    if (location.snippet) detail.append(sourcePreview(location));
  }
  detail.append(element("p", "muted provenance", `Reported in: ${item.reports.join(" · ")}`));
  const findingBundle = scopedPlaygroundBundle(playground.rules, item);
  if (findingBundle) detail.append(exportFindingButton(item, findingBundle));
  card.append(detail);
  return card;
}

function renderGroups(groups, start, mode) {
  // Page through the grouped order, repeating a group's heading if its findings span multiple pages.
  const nodes = [];
  let offset = 0;
  for (const group of groups) {
    const from = Math.max(0, start - offset);
    const to = Math.min(group.findings.length, start + pageSize - offset);
    offset += group.findings.length;
    if (from >= to) continue;
    const cards = group.findings.slice(from, to).map(findingCard);
    if (!group.label) nodes.push(...cards);
    else nodes.push(findingGroup(group, cards, mode));
  }
  byId("findings").replaceChildren(...nodes);
}

function findingGroup(group, cards, mode) {
  const key = `${mode}:${group.label}`;
  const section = element("details", "finding-group");
  section.open = !collapsedGroups.has(key);
  section.setAttribute("aria-label", group.label);
  section.addEventListener("toggle", () => {
    if (!section.isConnected) return;
    if (section.open) collapsedGroups.delete(key);
    else collapsedGroups.add(key);
  });
  const heading = element("summary", "group-heading");
  const count = group.findings.length;
  heading.append(element("h3", "", group.label));
  const sample = group.findings[0];
  if (mode === "diagnostic" && sample?.tool === "rSpot" && playground.rules?.[sample.rule]) {
    heading.append(exportRuleButton(sample.rule));
  }
  heading.append(element("span", "muted", `${count} finding${count === 1 ? "" : "s"}`));
  section.append(heading, ...cards);
  return section;
}

function renderHotspots(containerId, items, filterValue) {
  const counts = new Map();
  for (const item of items) {
    const key = filterValue(item);
    if (!key) continue;
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  const top = [...counts.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).slice(0, 5);
  const max = top[0]?.[1] ?? 1;
  byId(containerId).replaceChildren(...top.map(([name, count]) => {
    const button = element("button", "hotspot-item");
    button.type = "button";
    button.title = `Filter findings for ${name}`;
    const row = element("span", "hotspot-row");
    row.append(element("span", "hotspot-name", name), element("span", "hotspot-count", String(count)));
    const track = element("span", "hotspot-track");
    const fill = element("span", "hotspot-fill");
    fill.style.width = `${Math.max(8, Math.round((count / max) * 100))}%`;
    track.append(fill);
    button.append(row, track);
    button.addEventListener("click", () => {
      byId("query").value = name;
      page = 0;
      renderFindings();
      byId("findings-title").scrollIntoView({ behavior: "smooth", block: "start" });
    });
    return button;
  }));
}

function renderInsights(totals) {
  const total = totals.errors + totals.warnings + totals.notes;
  const pill = byId("health-pill");
  const fixCount = findings.filter(item => item.fixAvailable).length;
  const fixBadge = byId("fix-summary");
  fixBadge.hidden = fixCount === 0;
  fixBadge.textContent = `${fixCount} auto-fixable`;
  if (!total) {
    pill.className = "health-pill is-clean";
    pill.replaceChildren(element("strong", "", "All clear"), element("span", "", "0 findings detected"));
    byId("insights").hidden = true;
    return;
  }
  if (totals.errors > 0) {
    pill.className = "health-pill is-error";
    pill.replaceChildren(element("strong", "", `${totals.errors} error${totals.errors === 1 ? "" : "s"}`),
      element("span", "", `${total} total findings`));
  } else {
    pill.className = "health-pill is-warn";
    pill.replaceChildren(element("strong", "", "No errors"),
      element("span", "", `${total} warning${total === 1 ? "" : "s"} / note${total === 1 ? "" : "s"}`));
  }
  byId("insights").hidden = false;
  const segments = [
    ["error", totals.errors], ["warning", totals.warnings], ["note", totals.notes],
  ].filter(([, count]) => count > 0);
  byId("breakdown-label").textContent = segments
    .map(([name, count]) => `${Math.round((count / total) * 100)}% ${name}`).join(" · ");
  byId("severity-bar").replaceChildren(...segments.map(([name, count]) => {
    const seg = element("span", `bar-seg ${name}`);
    seg.style.width = `${(count / total) * 100}%`;
    seg.title = `${count} ${name}`;
    return seg;
  }));
  renderHotspots("top-rules", findings, item => item.rule);
  renderHotspots("top-files", findings, item => item.locations[0]?.path || "");
}

function renderFacetOptions(containerId, items, selected, groupId = "") {
  const container = byId(containerId);
  if (groupId) byId(groupId).hidden = items.length === 0;
  const options = items.map(item => {
    const label = element("label", "facet-option");
    const checkbox = document.createElement("input");
    checkbox.type = "checkbox";
    checkbox.value = item.value;
    checkbox.checked = selected.has(item.value);
    checkbox.addEventListener("change", () => {
      if (checkbox.checked) selected.add(item.value);
      else selected.delete(item.value);
      page = 0;
      renderFindings();
    });
    const name = element("span", `facet-label ${item.label ? item.value : ""}`.trim(), item.label ?? item.value);
    const count = element("span", "facet-count", String(item.count));
    if (item.label) label.append(checkbox, element("span", `facet-dot ${item.value}`), name, count);
    else label.append(checkbox, name, count);
    return label;
  });
  container.replaceChildren(...options);
}

function syncExpandButton() {
  const cards = [...document.querySelectorAll(".finding")];
  const anyClosed = cards.some(card => !card.open);
  byId("toggle-all").textContent = anyClosed ? "Expand all" : "Collapse all";
  byId("toggle-all").hidden = cards.length === 0;
}

function renderFindings() {
  const selected = filterFindings(findings, { query: byId("query").value,
    levels: selectedLevels, tools: selectedTools, tags: selectedTags });
  const pages = Math.max(1, Math.ceil(selected.length / pageSize));
  page = Math.min(page, pages - 1);
  const start = page * pageSize;
  const mode = byId("group").value;
  renderGroups(groupFindings(selected, mode), start, mode);
  if (!selected.length) {
    byId("findings").append(element("p", "empty",
      findings.length ? "No findings match these filters." : "All clear. No findings in this report collection."));
  }
  byId("page").textContent = `Page ${page + 1} of ${pages}`;
  byId("previous").disabled = page === 0;
  byId("next").disabled = page + 1 === pages;
  syncExpandButton();
}

function renderCollection() {
  const totals = summarize(findings);
  for (const [id, count] of Object.entries(totals)) byId(id).textContent = String(count);
  renderInsights(totals);
  byId("report-total").textContent = String(reports.length);
  byId("reports").replaceChildren(...reports.map(report => {
    const entry = element("li");
    const count = readSarif(report.sarif, report.name).length;
    entry.append(element("span", "report-name", report.name),
      element("span", "report-count", String(count)));
    return entry;
  }));
  const facets = facetCounts(findings);
  renderFacetOptions("level-filters", facets.levels, selectedLevels);
  renderFacetOptions("tool-filters", facets.tools, selectedTools, "tool-group");
  renderFacetOptions("tag-filters", facets.tags, selectedTags, "tag-group");
  renderFindings();
}

async function importFiles(event) {
  const input = event.target;
  const files = [...input.files];
  byId("import").disabled = true;
  byId("status").className = "";
  try {
    const incoming = [];
    for (const file of files) {
      try {
        const sarif = JSON.parse(await file.text());
        readSarif(sarif, file.name);
        incoming.push({ name: file.name, sarif });
      } catch (error) { throw new Error(`${file.name}: ${error.message}`); }
    }
    const combined = [...reports, ...incoming];
    const merged = mergeReports(combined);
    reports = combined;
    findings = merged;
    page = 0;
    renderCollection();
    byId("status").textContent = `Imported ${incoming.length} report(s). ${findings.length} unique findings in total.`;
  } catch (error) {
    byId("status").className = "error";
    byId("status").textContent = `Import failed. ${error.message} Your existing reports are unchanged.`;
  } finally {
    input.value = "";
    byId("import").disabled = false;
  }
}

function saveDashboard() {
  const copy = document.documentElement.cloneNode(true);
  copy.querySelector("#report-data").textContent = serializeReports(reports);
  const blob = new Blob(["<!doctype html>\n", copy.outerHTML], { type: "text/html;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const link = element("a");
  link.href = url;
  link.download = "rspot-dashboard.html";
  document.body.append(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
  byId("status").className = "";
  byId("status").textContent = "Dashboard saved with all imported reports.";
}

function toggleTheme() {
  const dark = document.documentElement.dataset.theme !== "dark";
  document.documentElement.dataset.theme = dark ? "dark" : "light";
  byId("theme").setAttribute("aria-label", `Switch to ${dark ? "light" : "dark"} theme`);
}

function toggleAllCards() {
  const cards = [...document.querySelectorAll(".finding")];
  const open = cards.some(card => !card.open);
  for (const card of cards) card.open = open;
  syncExpandButton();
}

for (const id of ["query", "group"]) {
  byId(id).addEventListener("input", () => { page = 0; renderFindings(); });
}
byId("clear").addEventListener("click", () => {
  byId("query").value = "";
  for (const selected of [selectedLevels, selectedTools, selectedTags]) selected.clear();
  for (const checkbox of document.querySelectorAll(".facet-option input[type='checkbox']")) {
    checkbox.checked = false;
  }
  page = 0;
  renderFindings();
});
byId("toggle-all").addEventListener("click", toggleAllCards);
byId("previous").addEventListener("click", () => { page--; renderFindings(); });
byId("next").addEventListener("click", () => { page++; renderFindings(); });
byId("import").addEventListener("click", () => byId("sarif-files").click());
byId("sarif-files").addEventListener("change", importFiles);
byId("save").addEventListener("click", saveDashboard);
byId("theme").addEventListener("click", toggleTheme);
document.addEventListener("keydown", event => {
  if (["INPUT", "SELECT", "TEXTAREA"].includes(document.activeElement?.tagName)) return;
  if (event.key === "/") { event.preventDefault(); byId("query").focus(); }
  if (event.key === "e") toggleAllCards();
  if (event.key === "t") toggleTheme();
});
if (!document.documentElement.dataset.theme && matchMedia("(prefers-color-scheme: dark)").matches) toggleTheme();
renderCollection();
