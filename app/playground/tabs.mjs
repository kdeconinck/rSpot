// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** A single editor surface with persistent rule and source buffers selected through file tabs. */
import { dom } from "./render.mjs";
import { renderExplorer } from "./project.mjs";

function openSet(app, key) {
  return (app[key] ??= new Set());
}

/** Initializes the open-tab sets to match the current workspace files. */
export function resetOpenTabs(app) {
  app.openDefinitions = new Set((app.workspace.definitions ?? []).map(file => file.path));
  app.openFiles = new Set(app.workspace.files.map(file => file.path));
}

function tabItem(path, active, onSelect, onClose) {
  const wrapper = dom("div", undefined, "editor-tab");
  wrapper.dataset.active = String(active);
  const tab = dom("button", path.split("/").at(-1));
  tab.title = path;
  tab.setAttribute("aria-pressed", String(active));
  tab.addEventListener("click", onSelect);
  const close = dom("button", "×", "tab-close");
  close.type = "button";
  close.title = `Close ${path}`;
  close.setAttribute("aria-label", `Close ${path}`);
  close.addEventListener("click", onClose);
  wrapper.append(tab, close);
  return wrapper;
}

function closeDefinition(app, path) {
  const open = openSet(app, "openDefinitions");
  const visible = (app.workspace.definitions ?? []).map(file => file.path).filter(item => open.has(item));
  const position = visible.indexOf(path);
  open.delete(path);
  if (app.activeEditor === "definition" && app.definitionPath === path) {
    const remaining = visible.filter(item => item !== path);
    app.selectDefinition(remaining[position] ?? remaining[position - 1] ?? "rules.rspot");
  } else showEditor(app, app.activeEditor);
}

function closeSource(app, path) {
  const open = openSet(app, "openFiles");
  const visible = app.workspace.files.map(file => file.path).filter(item => open.has(item));
  const position = visible.indexOf(path);
  open.delete(path);
  const active = app.workspace.files[app.selected];
  if (app.activeEditor === "source" && active?.path === path) {
    const remaining = visible.filter(item => item !== path);
    const next = remaining[position] ?? remaining[position - 1];
    if (next) app.select(app.workspace.files.findIndex(file => file.path === next));
    else app.selectDefinition("rules.rspot");
  } else showEditor(app, app.activeEditor);
}

function renderDefinitions(app) {
  const tree = document.getElementById("additional-definitions");
  const tabs = document.getElementById("definition-tabs");
  const open = openSet(app, "openDefinitions");
  tree.replaceChildren();
  tabs.replaceChildren();
  document.getElementById("definition-count").textContent = String(1 + (app.workspace.definitions?.length ?? 0));
  for (const file of app.workspace.definitions ?? []) {
    const active = app.activeEditor === "definition" && app.definitionPath === file.path;
    const item = dom("button", undefined, "explorer-file");
    item.title = file.path;
    item.setAttribute("aria-current", String(active));
    item.append(dom("span", "r", "file-icon rule-icon"), dom("span", file.path, "file-path"));
    item.addEventListener("click", () => app.selectDefinition(file.path));
    tree.append(item);
    if (open.has(file.path)) {
      tabs.append(tabItem(file.path, active, () => app.selectDefinition(file.path),
        () => closeDefinition(app, file.path)));
    }
  }
}

/** Renders source tabs and the target selector using workspace indices without changing file order. */
export function renderFileTabs(app) {
  const tabs = document.getElementById("source-tabs");
  const targets = document.getElementById("context-file");
  const open = openSet(app, "openFiles");
  tabs.replaceChildren();
  targets.replaceChildren();
  app.workspace.files.forEach((file, index) => {
    const active = app.activeEditor === "source" && index === app.selected;
    if (open.has(file.path)) {
      tabs.append(tabItem(file.path, active, () => app.select(index), () => closeSource(app, file.path)));
    }
    const option = dom("option", file.path);
    option.value = String(index);
    targets.append(option);
  });
  targets.value = String(app.selected);
  targets.disabled = !app.workspace.files.length;
}

/** Selects the visible buffer while keeping the other editor and its native undo history mounted. */
export function showEditor(app, name) {
  app.activeEditor = name;
  const definition = name === "definition";
  document.getElementById("definition-panel").hidden = !definition;
  document.getElementById("source-panel").hidden = definition;
  const entry = !app.definitionPath || app.definitionPath === "rules.rspot";
  document.getElementById("definition-tab").setAttribute("aria-pressed", String(definition && entry));
  document.getElementById("rules-file").setAttribute("aria-current", String(definition && entry));
  const breadcrumb = document.getElementById("editor-breadcrumb");
  const label = definition ? app.definitionPath ?? "rules.rspot"
    : app.workspace.files[app.selected]?.path ?? "No input files";
  breadcrumb.textContent = label;
  breadcrumb.title = label;
  for (const id of ["remove", "rename-file"]) {
    const action = document.getElementById(id);
    action.hidden = definition && entry;
    action.disabled = definition ? entry : !app.workspace.files[app.selected];
  }
  renderDefinitions(app);
  renderFileTabs(app);
  renderExplorer(app);
  const activeTab = document.getElementById("editor-tabs")
    ?.querySelector?.('.editor-tab[data-active="true"], #definition-tab[aria-pressed="true"]');
  activeTab?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
}
