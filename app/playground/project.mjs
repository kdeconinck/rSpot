// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Workspace tree and archive interactions, separated from editor and analysis scheduling. */
import { dom } from "./render.mjs";
import { addDefinition, addFile, definitionFiles, normalizePath } from "./workspace.mjs";
import { exportWorkspace, importWorkspace } from "./archive.mjs";
import { exampleDescriptions, exampleWorkspace } from "./examples.mjs";
import { wireDefinitionImport } from "./rule-import.mjs";

/** Describes the active source using a small language label and a consistent file icon. */
export function fileLanguage(path) {
  const ext = path.split(".").at(-1).toLowerCase();
  return { api: "Route DSL", cs: "C#", js: "JavaScript", ts: "TypeScript", json: "JSON", py: "Python",
    pyi: "Python stub", rs: "Rust", txt: "Plain text", policy: "Policy DSL", handler: "Handler DSL",
    svc: "Service catalog", dep: "Dependency graph", conf: "Config", cfg: "Config", list: "Allow/Deny list",
    doc: "Route docs", waiver: "Waivers", own: "Owners" }[ext] ?? ext.toUpperCase();
}

/** Renders grouped file paths with accessible active-file state and source selection. */
export function renderExplorer(app) {
  const tree = document.getElementById("file-tree");
  tree.replaceChildren();
  app.collapsedFolders ??= new Set();
  document.getElementById("file-count").textContent = String(app.workspace.files.length);
  let directory = null;
  app.workspace.files.forEach((file, index) => {
    const folder = file.path.includes("/") ? file.path.slice(0, file.path.lastIndexOf("/")) : "";
    if (folder && folder !== directory) {
      const collapsed = app.collapsedFolders.has(folder);
      const toggle = dom("button", undefined, "folder-label");
      toggle.title = folder;
      toggle.setAttribute("aria-expanded", String(!collapsed));
      toggle.setAttribute("aria-label", `Toggle folder ${folder}`);
      toggle.append(dom("span", collapsed ? "▸" : "▾", "folder-icon"));
      toggle.append(dom("span", folder, "file-path"));
      toggle.addEventListener("click", () => {
        if (collapsed) app.collapsedFolders.delete(folder);
        else app.collapsedFolders.add(folder);
        renderExplorer(app);
      });
      tree.append(toggle);
    }
    directory = folder;
    const button = dom("button", undefined, "explorer-file");
    button.title = file.path;
    button.hidden = app.collapsedFolders.has(folder);
    button.setAttribute("aria-current", String(app.activeEditor === "source" && index === app.selected));
    button.append(dom("span", file.path.endsWith(".json") ? "{ }" : "◇", "file-icon"));
    button.append(dom("span", file.path.split("/").at(-1), "file-path"));
    button.addEventListener("click", () => app.select(index));
    tree.append(button);
  });
  const add = dom("button", "+  Add source file", "explorer-file muted");
  add.addEventListener("click", () => document.getElementById("new-file").click());
  tree.append(add);
}

function wireArchive(app) {
  const archive = document.getElementById("archive");
  const importButton = document.getElementById("import");
  importButton.addEventListener("click", () => archive.click());
  archive.addEventListener("change", async () => {
    const file = archive.files[0];
    if (!file) return;
    importButton.disabled = true;
    try {
      if (file.size > 16 * 1024 * 1024) throw new Error("ZIP exceeds 16 MiB.");
      app.replace(await importWorkspace(new Uint8Array(await file.arrayBuffer())));
    } catch (error) { app.status(error.message, true); }
    finally { archive.value = ""; importButton.disabled = false; }
  });
  document.getElementById("export").addEventListener("click", () => {
    try {
      const url = URL.createObjectURL(new Blob([exportWorkspace(app.workspace)], { type: "application/zip" }));
      const link = dom("a");
      link.href = url;
      link.download = "rspot-workspace.zip";
      link.click();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      app.status("Workspace exported · definitions + source files");
    } catch (error) { app.status(error.message, true); }
  });
}

function editingFile(app) {
  return app.activeEditor === "definition"
    ? app.workspace.definitions?.find(file => file.path === app.definitionPath)
    : app.workspace.files[app.selected];
}

function wireRename(app) {
  const dialog = document.getElementById("rename-dialog");
  const path = document.getElementById("rename-path");
  const error = document.getElementById("rename-error");
  document.getElementById("rename-file").addEventListener("click", () => {
    const file = editingFile(app);
    if (!file) return;
    path.value = file.path;
    error.textContent = "";
    dialog.showModal();
    path.focus();
  });
  document.getElementById("cancel-rename").addEventListener("click", () => dialog.close());
  document.getElementById("rename-form").addEventListener("submit", event => {
    event.preventDefault();
    try {
      const normalized = normalizePath(path.value);
      const file = editingFile(app);
      if (!file) return;
      const definition = app.activeEditor === "definition";
      const files = definition ? definitionFiles(app.workspace) : app.workspace.files;
      if (files.some(existing => existing !== file && existing.path === normalized)) {
        throw new Error(`File already exists: ${normalized}`);
      }
      if (definition && (!normalized.endsWith(".rspot") || normalized.startsWith("files/"))) {
        throw new Error("Use a .rspot path outside the reserved files/ directory.");
      }
      const oldPath = file.path;
      file.path = normalized;
      const open = definition ? app.openDefinitions : app.openFiles;
      if (open?.delete(oldPath)) open.add(normalized);
      app.changed();
      if (definition) app.selectDefinition(normalized);
      else app.select(app.selected);
      dialog.close();
    } catch (failure) { error.textContent = failure.message; }
  });
}

/** Wires file creation/removal, atomic ZIP replacement, and deliberate example loading. */
export function wireProject(app) {
  function create(definition) {
    app.creatingDefinition = definition;
    document.getElementById("add-file").hidden = false;
    document.getElementById("path-label").textContent = definition ? "Definition file path" : "Relative file path";
    document.getElementById("path").placeholder = definition ? "rules/checks.rspot" : "src/example.cs";
    document.getElementById("path").focus();
  }
  document.getElementById("new-file").addEventListener("click", () => create(false));
  document.getElementById("new-definition").addEventListener("click", () => create(true));
  document.getElementById("new-definition-tab").addEventListener("click", () => create(true));
  document.getElementById("add-file").addEventListener("submit", event => {
    event.preventDefault();
    try {
      const path = document.getElementById("path").value;
      const definition = app.creatingDefinition;
      const selected = definition ? addDefinition(app.workspace, { path }) : addFile(app.workspace, path);
      document.getElementById("path").value = "";
      document.getElementById("add-file").hidden = true;
      app.changed();
      if (definition) app.selectDefinition(selected);
      else app.select(selected);
    } catch (error) { app.status(error.message, true); }
  });
  document.getElementById("remove").addEventListener("click", () => {
    if (app.activeEditor === "definition") {
      if (app.definitionPath === "rules.rspot") return;
      app.openDefinitions?.delete(app.definitionPath);
      app.workspace.definitions = app.workspace.definitions?.filter(file => file.path !== app.definitionPath) ?? [];
      app.changed();
      app.selectDefinition("rules.rspot");
      return;
    }
    const removed = app.workspace.files.splice(app.selected, 1)[0];
    if (removed) app.openFiles?.delete(removed.path);
    app.changed();
    app.select(Math.max(0, app.selected - 1));
  });
  const examples = document.getElementById("example");
  function describe() {
    document.getElementById("example-description").textContent =
      exampleDescriptions[examples.value] ?? "Blank workspace — choose an example or write a rule.";
  }
  examples.addEventListener("change", describe);
  describe();
  const confirm = document.getElementById("confirm-example");
  function load() {
    app.replace(examples.value ? exampleWorkspace(examples.value) : { definition: "", files: [] });
    confirm.close();
  }
  document.getElementById("load-example").addEventListener("click", () => app.dirty ? confirm.showModal() : load());
  document.getElementById("confirm-load").addEventListener("click", load);
  document.getElementById("cancel-example").addEventListener("click", () => confirm.close());
  wireArchive(app);
  wireRename(app);
  wireDefinitionImport(app);
}
