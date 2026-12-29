// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Editable virtual workspace and operation routing for the offline playground. */
export const initialDefinition = `// Starter policy: flag leftover TODO words in plain-text files.
// 1. Choose which files to scan with 'source <name> from "<glob>"'.
source txt from "**/*.txt" {
  // 2. Capture identifier tokens as 'Item' facts so they show up in the Facts view.
  fact Item match name:ident

  // 3. Flag any identifier matching "TODO".
  //    'name:"TODO"' binds the matched text to 'name' so '{name}' renders it in 'message'.
  //    'why' adds guidance explaining how to fix the finding.
  warn NO_TODO
    forbid name:"TODO"
    message "Remove {name}."
    why "Finish the work before shipping."
}

// 4. Inline test: run this snippet through 'txt' and expect NO_TODO on line 1.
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

/** Returns the fixed entry file followed by the workspace's additional definition files. */
export function definitionFiles(workspace) {
  return [{ path: "rules.rspot", text: workspace.definition }, ...(workspace.definitions ?? [])];
}

/** Builds the browser engine's virtual definition project with an explicit entry point. */
export function definitionRequest(workspace) {
  return { entry: "rules.rspot", files: definitionFiles(workspace) };
}

/** Updates the visible definition buffer without changing the other rule files. */
export function writeDefinition(workspace, path, text) {
  if (path === "rules.rspot") workspace.definition = text;
  else {
    const file = workspace.definitions?.find(file => file.path === path);
    if (!file) throw new Error(`Unknown definition: ${path}`);
    file.text = text;
  }
}

/** Adds a definition and, by default, imports it explicitly from the entry file. */
export function addDefinition(workspace, file, link = true) {
  const path = normalizePath(file.path);
  if (!path.endsWith(".rspot")) throw new Error("Definition files must use the .rspot extension.");
  if (path.startsWith("files/")) throw new Error("The files/ directory is reserved for ZIP source files.");
  if (definitionFiles(workspace).some(existing => existing.path === path)) {
    throw new Error(`Definition already exists: ${path}`);
  }
  const base = `Rules_${path.slice(0, -6).replace(/[^a-zA-Z0-9_]/gu, "_")}`;
  const existingText = definitionFiles(workspace).map(file => file.text ?? "").join("\n");
  let name = base;
  let suffix = 2;
  while (new RegExp(`\\bsource\\s+${name}\\b`, "u").test(existingText)) name = `${base}_${suffix++}`;
  const text = file.text ?? `source ${name} from "**/*.txt" {\n  // Add your rules here.\n}\n`;
  (workspace.definitions ??= []).push({ path, text });
  if (link) workspace.definition = `import ${JSON.stringify(path)}\n${workspace.definition}`;
  return path;
}

/** Runs project operations on all files and debugging operations on the selected file. */
export function runOperation(engine, operation, workspace, selected) {
  const definition = definitionRequest(workspace);
  if (operation === "analyze") return engine.analyze(definition, workspace.files);
  if (operation === "inspectAll") return engine.inspectAll(definition, workspace.files);
  if (operation === "suppressed") return engine.suppressed(definition, workspace.files);
  if (operation === "plan") return engine.plan(definition);
  if (operation === "test") return engine.test(definition);
  if (!["tokenize", "parse", "inspect"].includes(operation)) throw new Error("Unknown operation.");
  const file = workspace.files[selected];
  if (!file) throw new Error("Add or select a file to debug.");
  return engine[operation](definition, file);
}
