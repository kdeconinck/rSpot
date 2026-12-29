// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Minimal uncompressed UTF-8 ZIP writer matching the playground workspace archive format. */
const zipEncoder = new TextEncoder();
const zipLimit = 16 * 1024 * 1024;
const zipEntryLimit = 100;

function zipCrc32(bytes) {
  let crc = 0xffffffff;
  for (const byte of bytes) {
    crc ^= byte;
    for (let bit = 0; bit < 8; bit++) crc = (crc >>> 1) ^ (crc & 1 ? 0xedb88320 : 0);
  }
  return (crc ^ 0xffffffff) >>> 0;
}

function zipHeader(size, signature) {
  const bytes = new Uint8Array(size);
  const view = new DataView(bytes.buffer);
  view.setUint32(0, signature, true);
  return { bytes, view };
}

function zipJoin(parts) {
  const bytes = new Uint8Array(parts.reduce((sum, part) => sum + part.length, 0));
  let offset = 0;
  for (const part of parts) {
    bytes.set(part, offset);
    offset += part.length;
  }
  return bytes;
}

/** Builds a stored UTF-8 ZIP containing definition files at root and source files under files/. */
export function buildPlaygroundZip(bundle, blobs) {
  if (!bundle || !Array.isArray(bundle.definitions) || !bundle.definitions.length) {
    throw new Error("No playground bundle is available for this rule.");
  }
  const entries = [
    ...bundle.definitions.map(entry => [entry.path, blobs[entry.id] ?? ""]),
    ...(bundle.files ?? []).map(entry => [`files/${entry.path}`, blobs[entry.id] ?? ""]),
  ];
  if (entries.length > zipEntryLimit) {
    throw new Error("ZIP supports at most 100 definition and source files.");
  }
  const local = [];
  const central = [];
  let offset = 0;
  for (const [path, text] of entries) {
    const name = zipEncoder.encode(path);
    const data = zipEncoder.encode(text);
    const record = zipHeader(30, 0x04034b50);
    record.view.setUint16(4, 20, true);
    record.view.setUint16(6, 0x800, true);
    record.view.setUint16(12, 0x21, true);
    record.view.setUint32(14, zipCrc32(data), true);
    record.view.setUint32(18, data.length, true);
    record.view.setUint32(22, data.length, true);
    record.view.setUint16(26, name.length, true);
    const directory = zipHeader(46, 0x02014b50);
    directory.view.setUint16(4, 20, true);
    directory.bytes.set(record.bytes.subarray(4, 28), 6);
    directory.view.setUint32(42, offset, true);
    local.push(record.bytes, name, data);
    central.push(directory.bytes, name);
    offset += 30 + name.length + data.length;
    if (offset > zipLimit) throw new Error("Bundle exceeds the 16 MiB ZIP limit.");
  }
  const directory = zipJoin(central);
  const end = zipHeader(22, 0x06054b50);
  end.view.setUint16(8, entries.length, true);
  end.view.setUint16(10, entries.length, true);
  end.view.setUint32(12, directory.length, true);
  end.view.setUint32(16, offset, true);
  const bytes = zipJoin([...local, directory, end.bytes]);
  if (bytes.length > zipLimit) throw new Error("Bundle exceeds the 16 MiB ZIP limit.");
  return bytes;
}
