// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Browser transport for the rSpot WebAssembly engine. No server or package dependencies are required. */

/** Instantiates wasm bytes or a compiled WebAssembly.Module and returns the five browser operations.
 * Operations accept a definition string or a virtual project { entry, files: [{ path, text }] } with imports.
 */
export async function createEngine(bytes) {
  const loaded = await WebAssembly.instantiate(bytes, {});
  const instance = loaded.instance ?? loaded;
  return new BrowserEngine(instance.exports);
}

class BrowserEngine {
  constructor(exports) {
    this.exports = exports;
  }

  /** Returns tokens, unknown spans, and token definitions for one { path, text } file. */
  tokenize(definition, file) {
    return this.execute("tokenize", definition, [file]);
  }

  /** Returns token streams, rule matches, captures, and matched/skipped steps. */
  parse(definition, file) {
    return this.execute("parse", definition, [file]);
  }

  /** Returns extracted facts with typed fields and implicit file metadata. */
  inspect(definition, file) {
    return this.execute("inspect", definition, [file]);
  }

  /** Runs all inline single-file and multi-file tests. */
  test(definition) {
    return this.execute("test", definition, []);
  }

  /** Analyzes an array of { path, text } files, including cross-file uniqueness and joins. */
  analyze(definition, files) {
    return this.execute("analyze", definition, files);
  }

  /** Returns the lowered definition plan: imports, sources, presets, cross-fact order, and rules. */
  plan(definition) {
    return this.execute("plan", definition, []);
  }

  /** Returns workspace facts (including cross-fact computed and derived facts) and cross-file traces. */
  inspectAll(definition, files) {
    return this.execute("inspectAll", definition, files);
  }

  /** Returns diagnostics suppressed by inline spot:ignore comments across the workspace. */
  suppressed(definition, files) {
    return this.execute("suppressed", definition, files);
  }

  execute(operation, definition, files) {
    const encoder = new TextEncoder();
    let prefix;
    if (typeof definition === "string") prefix = [operation, definition];
    else if (definition && typeof definition.entry === "string" && Array.isArray(definition.files)) {
      prefix = [`project/${definition.files.length}/${operation}`, definition.entry,
        ...definition.files.flatMap(file => [file.path, file.text])];
    } else throw new TypeError("Use a definition string or a project with an entry path and definition files.");
    const parts = [...prefix, ...files.flatMap(file => [file.path, file.text])];
    if (parts.some(part => typeof part !== "string")) {
      throw new TypeError("Definitions, file paths, and file contents must be strings.");
    }
    const encoded = parts.map(part => encoder.encode(part));
    const length = encoded.reduce((sum, part) => sum + 4 + part.length, 0);
    if (length > 0xffffffff) throw new RangeError("Request exceeds the WebAssembly address space.");
    const pointer = this.exports.rspot_input(length) >>> 0;
    const memory = new DataView(this.exports.memory.buffer);
    let offset = pointer;
    for (const part of encoded) {
      memory.setUint32(offset, part.length, true);
      offset += 4;
      new Uint8Array(this.exports.memory.buffer, offset, part.length).set(part);
      offset += part.length;
    }
    const output = this.exports.rspot_run() >>> 0;
    const size = this.exports.rspot_output_len() >>> 0;
    const response = new Uint8Array(this.exports.memory.buffer, output, size);
    return JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(response));
  }
}
