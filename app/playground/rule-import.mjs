// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Atomic import of user-selected rule files, with explicit entry files retaining their authored import graph. */
import { addDefinition, normalizePath } from "./workspace.mjs";

/** Adds selected .rspot files together, or replaces the entry when rules.rspot is explicitly supplied. */
export function wireDefinitionImport(app) {
  const input = document.getElementById("definition-upload");
  const button = document.getElementById("import-definitions");
  button.addEventListener("click", () => input.click());
  input.addEventListener("change", async () => {
    const files = Array.from(input.files ?? []);
    if (!files.length) return;
    button.disabled = true;
    try {
      if (files.reduce((sum, file) => sum + file.size, 0) > 16 * 1024 * 1024) {
        throw new Error("Definition import exceeds 16 MiB.");
      }
      const definitions = await Promise.all(files.map(async file => ({ path: normalizePath(file.name),
        text: new TextDecoder("utf-8", { fatal: true }).decode(await file.arrayBuffer()) })));
      const entry = definitions.find(file => file.path === "rules.rspot");
      const staged = { definition: entry?.text ?? app.workspace.definition,
        definitions: (app.workspace.definitions ?? []).map(file => ({ ...file })) };
      const seen = new Set();
      for (const file of definitions) {
        if (seen.has(file.path)) throw new Error(`Duplicate selected definition: ${file.path}`);
        seen.add(file.path);
        if (file !== entry) addDefinition(staged, file, !entry);
      }
      app.workspace.definition = staged.definition;
      if (staged.definitions.length) app.workspace.definitions = staged.definitions;
      app.changed();
      for (const file of definitions) if (file !== entry) app.openDefinitions?.add(file.path);
      app.selectDefinition(entry ? "rules.rspot" : definitions.at(-1).path);
      app.status(`Imported ${definitions.length} definition file(s).`);
    } catch (error) { app.status(error.message, true); }
    finally { input.value = ""; button.disabled = false; }
  });
}
