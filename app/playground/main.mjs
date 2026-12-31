// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Workbench state, debounced analysis, result filtering, and editor navigation. */
import { definitionFiles, runOperation, writeDefinition } from "./workspace.mjs";
import { exampleDescriptions, exampleWorkspace } from "./examples.mjs";
import { createEditor } from "./editor.mjs";
import { createPlaygroundEngine } from "./transport.mjs";
import { emptyResults, renderResponse } from "./render.mjs";
import { fileLanguage, wireProject } from "./project.mjs";
import { wireLayout } from "./layout.mjs";
import { resetOpenTabs, showEditor } from "./tabs.mjs";
import { createOverview } from "./overview.mjs";
import { applyAllFixes, applySingleFix } from "./fix.mjs";
import { collectRuleTags } from "./plan.mjs";

function initialExampleState() {
  try {
    const raw = new URLSearchParams(globalThis.location?.search ?? "").get("example");
    if (!raw) return { name: "", missing: "" };
    if (Object.hasOwn(exampleDescriptions, raw)) return { name: raw, missing: "" };
    return { name: "", missing: raw };
  } catch { /* Ignore unavailable or malformed location objects. */ }
  return { name: "", missing: "" };
}

function syncExamplePicker(name) {
  const picker = get("example");
  const options = picker.options ? [...picker.options] : picker.querySelectorAll?.("option") ?? [];
  const hasOption = Boolean(name) && options.some(option => option.value === name);
  picker.value = hasOption ? name : "";
}

function isBlankWorkspace(workspace) {
  return !workspace.definition.trim() && !(workspace.definitions?.length) && !workspace.files.length;
}

const get = id => document.getElementById(id);
const { name: startExample, missing: missingExample } = initialExampleState();
const initialWorkspace = startExample ? exampleWorkspace(startExample) : { definition: "", files: [] };
const app = { workspace: initialWorkspace, selected: 0, dirty: false, activeEditor: "definition" };
app.definitionPath = "rules.rspot";
resetOpenTabs(app);
let operation = "analyze";
let representation = "visual";
let engine;
let lastResponse = null;
let lastSuppressed = [];
let revision = 0;
let debounce;
const overview = createOverview(app, () => engine);

function status(message, error = false) {
  get("status").textContent = message;
  get("status").dataset.error = String(error);
}

function renderCurrent() {
  if (!lastResponse) return;
  const planResponse = overview.get("plan")?.response;
  const ruleTags = operation === "analyze" && planResponse?.ok ? collectRuleTags(planResponse.result) : null;
  renderResponse(get("output"), operation, lastResponse, {
    definition: app.workspace.definition, definitions: definitionFiles(app.workspace),
    files: app.workspace.files, file: app.workspace.files[app.selected],
    severity: get("severity").value, query: get("search").value.trim(), mode: representation,
    showIgnored: get("show-ignored").checked, showSuppressed: get("show-suppressed").checked,
    suppressed: lastSuppressed, ruleTags, navigate, applyFix: applyDiagnosticFix,
  });
}

function resultSummary(response) {
  if (!response.ok) return `${response.errors.length} engine error(s)`;
  const items = response.result;
  if (operation === "analyze") {
    const counts = ["error", "warn", "info"].map(level => items.filter(item => item.severity === level).length);
    get("diagnostic-count").textContent = String(items.length);
    const errors = `${counts[0]} error${counts[0] === 1 ? "" : "s"}`;
    const warnings = `${counts[1]} warning${counts[1] === 1 ? "" : "s"}`;
    const sup = lastSuppressed.length ? ` · ${lastSuppressed.length} suppressed` : "";
    return `${errors} · ${warnings} · ${counts[2]} info${sup}`;
  }
  if (operation === "plan") {
    const facts = items.sources.reduce((sum, item) => sum + (item.facts?.length ?? 0), 0);
    const rules = items.sources.reduce((sum, item) => sum + (item.rules?.length ?? 0), 0)
      + (items.uniqueRules?.length ?? 0) + items.joins.length + items.groups.length
      + (items.queries?.length ?? 0) + (items.requireAny?.length ?? 0);
    const parts = [`${items.sources.length} source${items.sources.length === 1 ? "" : "s"}`];
    if (facts) parts.push(`${facts} fact${facts === 1 ? "" : "s"}`);
    if (items.crossPlan.length) parts.push(`${items.crossPlan.length} derive/compute`);
    parts.push(`${rules} rule${rules === 1 ? "" : "s"}`);
    return parts.join(" · ");
  }
  if (operation === "test") {
    const passed = items.filter(item => item.passed).length;
    return `${passed} passed · ${items.length - passed} failed`;
  }
  if (operation === "tokenize") {
    const recognized = items.reduce((sum, item) => sum + item.data.tokens.length, 0);
    const unknown = items.reduce((sum, item) => sum + item.data.unknown.length, 0);
    const ignored = items.reduce((sum, item) => sum + (item.data.ignored?.length ?? 0), 0);
    return `${recognized} tokens · ${unknown} unknown · ${ignored} ignored`;
  }
  if (operation === "parse") {
    const rules = items.reduce((sum, item) => sum + item.data.matches.length, 0);
    const facts = items.reduce((sum, item) => sum + (item.data.factMatches?.length ?? 0), 0);
    get("parse-count").textContent = String(rules + facts);
    return `${rules} rule matches · ${facts} fact matches`;
  }
  const count = items.facts.reduce((sum, item) => sum + item.data.length, 0);
  get("fact-count").textContent = String(count);
  return `${count} facts · ${items.unique.length} unique · ${items.groups.length} groups · ${items.joins.length} joins`;
}

function scope() {
  const debug = ["tokenize", "parse"].includes(operation);
  get("run-label").textContent = { analyze: "Run analysis", plan: "Inspect plan", tokenize: "Tokenize file",
    parse: "Parse file", inspectAll: "Inspect facts", test: "Run tests" }[operation];
  get("result-scope").textContent = debug ? app.workspace.files[app.selected]?.path ?? "No active file"
    : operation === "plan" ? "Definition suite"
      : operation === "test" ? "Inline rule tests" : `Entire workspace · ${app.workspace.files.length} files`;
  get("severity").hidden = operation !== "analyze";
  get("suppressed-toggle").hidden = operation !== "analyze" || !lastSuppressed.length;
  const fixable = operation === "analyze" && lastResponse?.ok
    ? lastResponse.result.filter(item => item.fix && item.path).length : 0;
  const fixAll = get("apply-all-fixes");
  fixAll.hidden = !fixable;
  if (fixable) {
    fixAll.textContent = fixable === 1 ? "Apply fix (1)" : `Apply all fixes (${fixable})`;
    fixAll.title = "Apply all auto-fixes across the workspace (multi-pass)";
  }
  get("ignored-toggle").hidden = operation !== "tokenize";
  get("representation").hidden = !["parse", "inspectAll", "plan"].includes(operation);
  get("search").disabled = representation === "raw" && ["parse", "inspectAll", "plan"].includes(operation);
  get("view-hint").textContent = { analyze: "Click a finding to jump to its source.",
    plan: "Shows what will run, in what order, and why.",
    tokenize: "Toggle Ignored to view skipped comments and strings.",
    parse: "Captures, where checks, and fact patterns link to source.",
    inspectAll: "Includes cross-fact fields, derive/transitive rows, and traces.",
    test: "Tests run against in-memory fixtures." }[operation];
}

function present(response, elapsed) {
  lastResponse = response;
  scope();
  get("elapsed").textContent = `${elapsed.toFixed(1)} ms`;
  get("result-summary").textContent = resultSummary(response);
  overview.capture(operation, response, elapsed);
  renderCurrent();
  const failedTests = operation === "test" && response.ok && response.result.some(item => !item.passed);
  const completed = failedTests ? "Inline tests completed with failures"
    : "Analysis complete · ready for your next edit";
  status(response.ok ? completed : "Fix the reported errors to continue", !response.ok || failedTests);
}

function openView() {
  const cached = overview.get(operation);
  if (!cached) return run();
  revision++;
  clearTimeout(debounce);
  present(cached.response, cached.elapsed);
}

async function run() {
  clearTimeout(debounce);
  if (!engine) return;
  if (isBlankWorkspace(app.workspace)) {
    lastResponse = null;
    lastSuppressed = [];
    get("elapsed").textContent = "—";
    get("result-summary").textContent = "";
    get("diagnostic-count").textContent = "0";
    get("suppressed-toggle").hidden = true;
    get("apply-all-fixes").hidden = true;
    get("output").replaceChildren();
    emptyResults(get("output"), "Start from scratch",
      "Choose an example above or write a rule in rules.rspot.", "✦");
    status("Ready · choose an example or write a rule");
    return;
  }
  const current = ++revision;
  const started = performance.now();
  status("Running locally…");
  scope();
  try {
    const response = await runOperation(engine, operation, app.workspace, app.selected);
    if (operation === "analyze" && response.ok) {
      const sup = await runOperation(engine, "suppressed", app.workspace, app.selected);
      lastSuppressed = sup.ok ? sup.result : [];
      if (!overview.get("plan")) {
        const planResponse = await runOperation(engine, "plan", app.workspace, app.selected);
        if (current === revision) overview.capture("plan", planResponse);
      }
    }
    if (current !== revision) return;
    present(response, performance.now() - started);
    overview.refresh();
  } catch (error) {
    if (current !== revision) return;
    lastResponse = null;
    get("output").replaceChildren();
    emptyResults(get("output"), "Couldn't run this view", error.message, "!");
    status(error.message, true);
  }
}

function changed() {
  revision++;
  app.dirty = true;
  lastResponse = null;
  lastSuppressed = [];
  overview.invalidate();
  get("diagnostic-count").textContent = "·";
  get("result-summary").textContent = "";
  get("apply-all-fixes").hidden = true;
  get("output").replaceChildren();
  emptyResults(get("output"), get("auto-run").checked ? "Updating analysis…" : "Changes ready to analyze",
    get("auto-run").checked ? "Results refresh after you finish typing."
      : "Run analysis or press Ctrl / ⌘ + Enter.", "↻");
  status("Workspace edited · results pending");
  clearTimeout(debounce);
  if (get("auto-run").checked) debounce = setTimeout(run, 350);
}

const ruleEditor = createEditor("definition", text => {
  writeDefinition(app.workspace, app.definitionPath, text);
  changed();
});
const sourceEditor = createEditor("source", text => {
  if (app.workspace.files[app.selected]) app.workspace.files[app.selected].text = text;
  get("source-size").textContent = `${new TextEncoder().encode(text).length} bytes · UTF-8`;
  changed();
});

function select(index) {
  const previous = app.selected;
  app.selected = index;
  if (previous !== index) overview.targetChanged();
  const file = app.workspace.files[index];
  if (file) app.openFiles.add(file.path);
  if (file?.path.includes("/")) app.collapsedFolders?.delete(file.path.slice(0, file.path.lastIndexOf("/")));
  if (previous !== index || get("source").value !== (file?.text ?? "")) sourceEditor.set(file?.text ?? "");
  get("source").disabled = !file;
  get("remove").disabled = !file;
  get("file-label").textContent = file?.path ?? "Add a source file to start";
  get("source-language").textContent = file ? fileLanguage(file.path) : "No file";
  get("source-size").textContent = `${new TextEncoder().encode(file?.text ?? "").length} bytes · UTF-8`;
  showEditor(app, "source");
  overview.refresh();
  scope();
  if (["tokenize", "parse"].includes(operation)) {
    lastResponse = null;
    get("output").replaceChildren();
    openView();
  }
}

function selectDefinition(path) {
  const file = definitionFiles(app.workspace).find(file => file.path === path);
  if (!file) return;
  if (path !== "rules.rspot") app.openDefinitions.add(path);
  const previous = app.definitionPath;
  app.definitionPath = path;
  if (previous !== path || get("definition").value !== file.text) ruleEditor.set(file.text);
  showEditor(app, "definition");
}

function navigate(target) {
  if (!target.span) return;
  document.body.classList.remove("results-expanded");
  get("expand-results").setAttribute("aria-pressed", "false");
  get("expand-results").setAttribute("aria-label", "Expand results");
  get("expand-results").title = "Expand results";
  if (target.kind === "definition") { selectDefinition(target.path ?? "rules.rspot"); ruleEditor.jump(target.span); }
  else {
    const index = app.workspace.files.findIndex(file => file.path === target.path);
    if (index < 0) return;
    if (index !== app.selected) select(index);
    else showEditor(app, "source");
    sourceEditor.jump(target.span);
  }
}

function replace(workspace) {
  revision++;
  clearTimeout(debounce);
  app.workspace = workspace;
  app.definitionPath = "rules.rspot";
  app.dirty = false;
  resetOpenTabs(app);
  lastResponse = null;
  lastSuppressed = [];
  overview.invalidate();
  get("apply-all-fixes").hidden = true;
  get("search").value = "";
  get("severity").value = "all";
  ruleEditor.set(workspace.definition);
  select(0);
  showEditor(app, "definition");
  run();
}

async function copyResults() {
  if (!lastResponse) return status("Run a view before copying its results.");
  const text = JSON.stringify(lastResponse, null, 2);
  try {
    if (navigator.clipboard?.writeText) await navigator.clipboard.writeText(text);
    else {
      const buffer = document.createElement("textarea");
      buffer.value = text;
      buffer.style.position = "fixed";
      buffer.style.opacity = "0";
      document.body.append(buffer);
      buffer.select();
      const copied = document.execCommand("copy");
      buffer.remove();
      if (!copied) throw new Error("Clipboard unavailable in this browser.");
    }
    status("Full engine response copied as JSON");
  } catch (error) { status(error.message, true); }
}

function syncActiveSourceEditor() {
  const file = app.workspace.files[app.selected];
  if (!file) return;
  if (get("source").value !== file.text) sourceEditor.set(file.text);
  get("source-size").textContent = `${new TextEncoder().encode(file.text).length} bytes · UTF-8`;
}

async function applyDiagnosticFix(item) {
  const outcome = applySingleFix(app.workspace, item);
  if (!outcome.changed) return status(`No change needed for ${item.ruleId}.`);
  app.dirty = true;
  overview.invalidate();
  const targetIndex = app.workspace.files.findIndex(file => file.path === outcome.path);
  if (targetIndex >= 0 && targetIndex === app.selected) syncActiveSourceEditor();
  else if (targetIndex >= 0) select(targetIndex);
  await run();
  status(`Applied fix for ${item.ruleId} in ${outcome.path}`);
}

async function applyWorkspaceFixes() {
  if (!engine) return;
  const button = get("apply-all-fixes");
  button.disabled = true;
  try {
    const outcome = await applyAllFixes(engine, app.workspace);
    if (!outcome.ok) return status(outcome.errors?.[0]?.message ?? "Could not apply fixes.", true);
    if (!outcome.filesUpdated) {
      if (outcome.cycles.length) {
        return status(`Rolled back oscillating fix(es) in ${outcome.cycles.join(", ")}`, true);
      }
      return status("No auto-fixes changed any files.");
    }
    app.dirty = true;
    overview.invalidate();
    syncActiveSourceEditor();
    await run();
    const notes = [`Fixed ${outcome.appliedCount} issue(s) in ${outcome.filesUpdated} file(s)`];
    if (outcome.cycles.length) notes.push(`rolled back cycle in ${outcome.cycles.join(", ")}`);
    if (outcome.maxPassesReached) notes.push("max passes reached");
    status(notes.join(" · "), outcome.cycles.length > 0);
  } finally {
    button.disabled = false;
  }
}

Object.assign(app, { status, select, selectDefinition, replace, changed });
syncExamplePicker(startExample);
get("close-example-not-found").addEventListener("click", () => get("example-not-found").close());
wireProject(app);
wireLayout();
for (const id of ["rules-file", "definition-tab"]) get(id).addEventListener("click", () => {
  selectDefinition("rules.rspot");
  ruleEditor.focus();
});
get("context-file").addEventListener("change", () => select(Number(get("context-file").value)));
for (const [id, mode] of [["view-visual", "visual"], ["view-raw", "raw"]]) {
  get(id).addEventListener("click", () => {
    representation = mode;
    get("view-visual").setAttribute("aria-pressed", String(mode === "visual"));
    get("view-raw").setAttribute("aria-pressed", String(mode === "raw"));
    get("search").value = "";
    scope();
    renderCurrent();
  });
}
for (const [id, view] of [["metric-findings", "analyze"], ["metric-tokens", "tokenize"], ["metric-tests", "test"]]) {
  get(id).addEventListener("click", () => {
    for (const button of get("views").querySelectorAll("button")) if (button.dataset.operation === view) button.click();
  });
}
get("run").addEventListener("click", run);
get("apply-all-fixes").addEventListener("click", applyWorkspaceFixes);
get("auto-run").addEventListener("change", () => {
  clearTimeout(debounce);
  if (get("auto-run").checked) run();
});
for (const event of ["input", "change"]) {
  get("search").addEventListener(event, renderCurrent);
  get("severity").addEventListener(event, renderCurrent);
  get("show-ignored").addEventListener(event, renderCurrent);
  get("show-suppressed").addEventListener(event, renderCurrent);
}
get("copy-results").addEventListener("click", copyResults);
get("views").querySelectorAll("button").forEach(button => button.addEventListener("click", () => {
  revision++;
  operation = button.dataset.operation;
  get("views").querySelectorAll("button").forEach(tab => tab.setAttribute("aria-pressed", String(tab === button)));
  get("search").value = "";
  lastResponse = null;
  scope();
  return openView();
}));
document.addEventListener("keydown", event => {
  if ((event.ctrlKey || event.metaKey) && event.key === "Enter") { event.preventDefault(); run(); }
});

ruleEditor.set(app.workspace.definition);
select(0);
showEditor(app, "definition");
get("run").disabled = true;
status("Starting local WebAssembly engine…");
try {
  const bytes = Uint8Array.from(atob(globalThis.RSPOT_WASM), char => char.charCodeAt(0));
  engine = await createPlaygroundEngine(bytes);
  get("run").disabled = false;
  await run();
  await overview.refresh();
  if (missingExample) {
    get("missing-example-name").textContent = `"${missingExample}"`;
    get("example-not-found").showModal();
    status(`Example "${missingExample}" was not found`, true);
  }
} catch (error) {
  status(`Cannot load WebAssembly: ${error.message}`, true);
}
