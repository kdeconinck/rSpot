// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Browser event wiring for the bundled, file://-compatible playground. */
import { createEngine } from "../crates/rspot-wasm/browser.mjs";
import { starterWorkspace, addFile, runOperation } from "./workspace.mjs";
import { exportWorkspace, importWorkspace } from "./archive.mjs";
import { renderResponse } from "./render.mjs";

const get = id => document.getElementById(id);
let workspace = starterWorkspace();
let selected = 0;
let operation = "analyze";
let engine;

function status(message, error = false) {
  get("status").textContent = message;
  get("status").dataset.error = String(error);
}

function invalidate() {
  get("output").replaceChildren();
  status("Workspace changed. Run to refresh results.");
}

function showFile() {
  const file = workspace.files[selected];
  get("source").value = file?.text ?? "";
  get("source").disabled = !file;
  get("remove").disabled = !file;
  get("file-label").textContent = file?.path ?? "No files — add one to start";
}

function showWorkspace() {
  get("definition").value = workspace.definition;
  get("files").replaceChildren();
  workspace.files.forEach((file, index) => {
    const option = document.createElement("option");
    option.value = String(index);
    option.textContent = file.path;
    get("files").append(option);
  });
  get("files").value = String(selected);
  showFile();
  invalidate();
}

function run() {
  if (!engine) return;
  try {
    const response = runOperation(engine, operation, workspace, selected);
    renderResponse(get("output"), operation, response);
    const failures = operation === "test" && response.ok ? response.result.filter(item => !item.passed).length : 0;
    status(response.ok ? `${get("views").querySelector('[aria-pressed="true"]').textContent} complete`
      + (operation === "test" ? `: ${failures} failed.` : ".") : "Fix the reported errors and run again.",
    !response.ok || failures > 0);
  } catch (error) {
    status(error.message, true);
  }
}

get("definition").addEventListener("input", () => {
  workspace.definition = get("definition").value;
  invalidate();
});
get("source").addEventListener("input", () => {
  if (workspace.files[selected]) workspace.files[selected].text = get("source").value;
  invalidate();
});
get("files").addEventListener("change", () => {
  selected = Number(get("files").value);
  showFile();
  invalidate();
});
get("add-file").addEventListener("submit", event => {
  event.preventDefault();
  try {
    selected = addFile(workspace, get("path").value);
    get("path").value = "";
    showWorkspace();
  } catch (error) {
    status(error.message, true);
  }
});
get("remove").addEventListener("click", () => {
  workspace.files.splice(selected, 1);
  selected = Math.max(0, Math.min(selected, workspace.files.length - 1));
  showWorkspace();
});
get("views").querySelectorAll("button").forEach(button => button.addEventListener("click", () => {
  operation = button.dataset.operation;
  get("views").querySelectorAll("button").forEach(tab => tab.setAttribute("aria-pressed", String(tab === button)));
  run();
}));
get("run").addEventListener("click", run);
get("export").addEventListener("click", () => {
  try {
    const url = URL.createObjectURL(new Blob([exportWorkspace(workspace)], { type: "application/zip" }));
    const link = document.createElement("a");
    link.href = url;
    link.download = "rspot-workspace.zip";
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    status("Workspace exported.");
  } catch (error) {
    status(error.message, true);
  }
});
get("import").addEventListener("click", () => get("archive").click());
get("archive").addEventListener("change", async () => {
  const file = get("archive").files[0];
  if (!file) return;
  get("import").disabled = true;
  try {
    if (file.size > 16 * 1024 * 1024) throw new Error("ZIP exceeds 16 MiB.");
    const imported = await importWorkspace(new Uint8Array(await file.arrayBuffer()));
    workspace = imported;
    selected = 0;
    showWorkspace();
    run();
  } catch (error) {
    status(error.message, true);
  } finally {
    get("archive").value = "";
    get("import").disabled = false;
  }
});

showWorkspace();
get("run").disabled = true;
status("Loading engine…");
try {
  // The build embeds wasm so opening index.html from disk needs no fetch or module loader.
  const bytes = Uint8Array.from(atob(globalThis.RSPOT_WASM), char => char.charCodeAt(0));
  engine = await createEngine(bytes);
  get("run").disabled = false;
  run();
} catch (error) {
  status(`Cannot load WebAssembly: ${error.message}`, true);
}
