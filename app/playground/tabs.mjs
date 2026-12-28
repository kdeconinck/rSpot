// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** A single editor surface with persistent rule and source buffers selected through file tabs. */
import { dom } from "./render.mjs";
import { renderExplorer } from "./project.mjs";

function renderDefinitions(app) {
  const tree = document.getElementById("additional-definitions");
  const tabs = document.getElementById("definition-tabs");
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
    const tab = dom("button", file.path.split("/").at(-1));
    tab.title = file.path;
    tab.setAttribute("aria-pressed", String(active));
    tab.addEventListener("click", () => app.selectDefinition(file.path));
    tabs.append(tab);
  }
}

/** Renders source tabs and the target selector using workspace indices without changing file order. */
export function renderFileTabs(app) {
  const tabs = document.getElementById("source-tabs");
  const targets = document.getElementById("context-file");
  tabs.replaceChildren();
  targets.replaceChildren();
  app.workspace.files.forEach((file, index) => {
    const button = dom("button", file.path.split("/").at(-1));
    button.title = file.path;
    button.setAttribute("aria-pressed", String(app.activeEditor === "source" && index === app.selected));
    button.addEventListener("click", () => app.select(index));
    tabs.append(button);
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
  document.getElementById("editor-breadcrumb").textContent = definition ? app.definitionPath ?? "rules.rspot"
    : app.workspace.files[app.selected]?.path ?? "No input files";
  for (const id of ["remove", "rename-file"]) {
    const action = document.getElementById(id);
    action.hidden = definition && entry;
    action.disabled = definition ? entry : !app.workspace.files[app.selected];
  }
  renderDefinitions(app);
  renderFileTabs(app);
  renderExplorer(app);
}
