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
  meta.append(element("span", "tool-name", item.tool),
    element("code", "path", item.locations[0] ? locationLabel(item.locations[0]) : fallback));
  if (item.tags.length) {
    const tags = element("span", "tags");
    tags.setAttribute("aria-label", "Tags");
    for (const tag of item.tags) tags.append(element("span", "tag", tag));
    meta.append(tags);
  }
  summary.append(heading, meta);
  card.append(summary);
  const detail = element("div", "finding-detail");
  detail.append(element("p", "full-message", item.message));
  if (item.why) detail.append(element("p", "explanation", item.why));
  for (const location of item.locations) {
    detail.append(element("code", "location", locationLabel(location)));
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
    label.append(checkbox, name, count);
    return label;
  });
  container.replaceChildren(...options);
}

function renderFindings() {
  const selected = filterFindings(findings, { query: byId("query").value,
    levels: selectedLevels, tools: selectedTools, tags: selectedTags });
  const pages = Math.max(1, Math.ceil(selected.length / pageSize));
  page = Math.min(page, pages - 1);
  const start = page * pageSize;
  byId("shown").textContent = `${selected.length} of ${findings.length}`;
  const mode = byId("group").value;
  renderGroups(groupFindings(selected, mode), start, mode);
  if (!selected.length) {
    byId("findings").append(element("p", "empty",
      findings.length ? "No findings match these filters." : "All clear. No findings in this report collection."));
  }
  byId("page").textContent = `Page ${page + 1} of ${pages}`;
  byId("previous").disabled = page === 0;
  byId("next").disabled = page + 1 === pages;
}

function renderCollection() {
  const totals = summarize(findings);
  for (const [id, count] of Object.entries(totals)) byId(id).textContent = String(count);
  byId("reports").replaceChildren(...reports.map(report => {
    const entry = element("li");
    entry.append(element("span", "report-name", report.name),
      element("span", "report-count", `${readSarif(report.sarif, report.name).length} results`));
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
byId("previous").addEventListener("click", () => { page--; renderFindings(); });
byId("next").addEventListener("click", () => { page++; renderFindings(); });
byId("import").addEventListener("click", () => byId("sarif-files").click());
byId("sarif-files").addEventListener("change", importFiles);
byId("save").addEventListener("click", saveDashboard);
byId("theme").addEventListener("click", toggleTheme);
if (!document.documentElement.dataset.theme && matchMedia("(prefers-color-scheme: dark)").matches) toggleTheme();
renderCollection();
