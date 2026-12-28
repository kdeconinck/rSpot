// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Editable virtual workspace and operation routing for the offline playground. */
export const initialDefinition = `source txt from "**/*.txt" {
  fact Item match name:ident
  warn NO_TODO forbid name:"TODO" message "Remove {name}." why "Finish the work before shipping."
}
test "finds TODO" on txt """TODO""" expect NO_TODO at 1`;

/** Creates the starter workspace used on first load. */
export function starterWorkspace() {
  return { definition: initialDefinition, files: [{ path: "notes.txt", text: "Hello\nTODO\n" }] };
}

/** Validates portable relative paths and returns their canonical slash spelling. */
export function normalizePath(path) {
  const normalized = path.trim().replaceAll("\\", "/");
  if (!normalized || /[\x00-\x1f:*?"<>|]/u.test(normalized)
    || normalized.split("/").some(part => !part || part === "." || part === "..")) {
    throw new Error("Use a relative file path without empty, '.' or '..' segments.");
  }
  return normalized;
}

/** Inserts a file while rejecting paths that would overwrite another virtual file. */
export function addFile(workspace, path, text = "") {
  path = normalizePath(path);
  if (workspace.files.some(file => file.path === path)) throw new Error(`File already exists: ${path}`);
  workspace.files.push({ path, text });
  return workspace.files.length - 1;
}

/** Runs project operations on all files and debugging operations on the selected file. */
export function runOperation(engine, operation, workspace, selected) {
  if (operation === "analyze") return engine.analyze(workspace.definition, workspace.files);
  if (operation === "test") return engine.test(workspace.definition);
  if (!["tokenize", "parse", "inspect"].includes(operation)) throw new Error("Unknown operation.");
  const file = workspace.files[selected];
  if (!file) throw new Error("Add or select a file to debug.");
  return engine[operation](workspace.definition, file);
}
