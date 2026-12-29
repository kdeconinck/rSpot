// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Local worker transport keeps expensive analysis off the editor's interaction thread. */
import { createEngine } from "../crates/rspot-wasm/browser.mjs";

/** Instantiates the bundled engine in a blob worker, with a direct fallback where workers are unavailable. */
export async function createPlaygroundEngine(bytes) {
  if (typeof Worker === "undefined") return createEngine(bytes);
  const url = URL.createObjectURL(new Blob([globalThis.RSPOT_WORKER], { type: "text/javascript" }));
  let worker;
  try { worker = new Worker(url); }
  catch { URL.revokeObjectURL(url); return createEngine(bytes); }
  URL.revokeObjectURL(url);
  const pending = new Map();
  let sequence = 0;
  let workerFailure;
  const request = payload => new Promise((resolve, reject) => {
    if (workerFailure) { reject(workerFailure); return; }
    const id = sequence++;
    pending.set(id, { resolve, reject });
    worker.postMessage({ ...payload, id });
  });
  worker.onmessage = ({ data }) => {
    const task = pending.get(data.id);
    if (!task) return;
    pending.delete(data.id);
    if (data.error) task.reject(new Error(data.error));
    else task.resolve(data.result);
  };
  worker.onerror = event => {
    event.preventDefault();
    workerFailure = new Error(event.message || "Analysis worker stopped.");
    for (const task of pending.values()) task.reject(workerFailure);
    pending.clear();
  };
  try {
    await request({ bytes });
  } catch {
    worker.terminate();
    return createEngine(bytes);
  }
  return Object.fromEntries(
    ["analyze", "plan", "tokenize", "parse", "inspect", "inspectAll", "suppressed", "test"].map(operation => [
      operation,
      (definition, files) => request({ operation, definition, files }),
    ]),
  );
}
