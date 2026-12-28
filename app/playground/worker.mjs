// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Worker entry point bundled alongside the browser API for offline execution. */
import { createEngine } from "../crates/rspot-wasm/browser.mjs";

let workerEngine;
self.onmessage = async ({ data }) => {
  try {
    if (data.bytes) {
      workerEngine = await createEngine(data.bytes);
      self.postMessage({ id: data.id, result: true });
    } else {
      const result = workerEngine[data.operation](data.definition, data.files);
      self.postMessage({ id: data.id, result });
    }
  } catch (error) {
    self.postMessage({ id: data.id, error: error.message });
  }
};
