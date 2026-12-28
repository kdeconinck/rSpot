// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Dependency-free ZIP transport for an entry suite, imported definitions, and source files beneath files/. */
import { addDefinition, addFile, definitionFiles, normalizePath } from "./workspace.mjs";

const archiveLimit = 16 * 1024 * 1024;
const entryLimit = 100;
const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: true });

function crc32(bytes) {
  let crc = 0xffffffff;
  for (const byte of bytes) {
    crc ^= byte;
    for (let bit = 0; bit < 8; bit++) crc = (crc >>> 1) ^ (crc & 1 ? 0xedb88320 : 0);
  }
  return (crc ^ 0xffffffff) >>> 0;
}

function header(size, signature) {
  const bytes = new Uint8Array(size);
  const view = new DataView(bytes.buffer);
  view.setUint32(0, signature, true);
  return { bytes, view };
}

function join(parts) {
  const bytes = new Uint8Array(parts.reduce((sum, part) => sum + part.length, 0));
  let offset = 0;
  for (const part of parts) {
    bytes.set(part, offset);
    offset += part.length;
  }
  return bytes;
}

/** Exports a conventional, uncompressed UTF-8 ZIP that common archive tools can open. */
export function exportWorkspace(workspace) {
  const checked = { files: [] };
  for (const file of workspace.files) addFile(checked, file.path, file.text);
  for (const file of workspace.definitions ?? []) addDefinition(checked, file, false);
  checked.definition = workspace.definition;
  const entries = [...definitionFiles(checked).map(file => [file.path, file.text]),
    ...checked.files.map(file => [`files/${file.path}`, file.text])];
  if (entries.length > entryLimit) throw new Error("ZIP supports at most 99 additional definition or source files.");
  const local = [];
  const central = [];
  let offset = 0;
  for (const [path, text] of entries) {
    const name = encoder.encode(path);
    const data = encoder.encode(text);
    if (name.length > 65535) throw new Error("File path is too long for ZIP.");
    const record = header(30, 0x04034b50);
    record.view.setUint16(4, 20, true);
    record.view.setUint16(6, 0x800, true);
    record.view.setUint16(12, 0x21, true);
    record.view.setUint32(14, crc32(data), true);
    record.view.setUint32(18, data.length, true);
    record.view.setUint32(22, data.length, true);
    record.view.setUint16(26, name.length, true);
    const directory = header(46, 0x02014b50);
    directory.view.setUint16(4, 20, true);
    directory.bytes.set(record.bytes.subarray(4, 28), 6);
    directory.view.setUint32(42, offset, true);
    local.push(record.bytes, name, data);
    central.push(directory.bytes, name);
    offset += 30 + name.length + data.length;
    if (offset > archiveLimit) throw new Error("Workspace exceeds the 16 MiB ZIP limit.");
  }
  const directory = join(central);
  const end = header(22, 0x06054b50);
  end.view.setUint16(8, entries.length, true);
  end.view.setUint16(10, entries.length, true);
  end.view.setUint32(12, directory.length, true);
  end.view.setUint32(16, offset, true);
  const bytes = join([...local, directory, end.bytes]);
  if (bytes.length > archiveLimit) throw new Error("Workspace exceeds the 16 MiB ZIP limit.");
  return bytes;
}

async function inflate(bytes, expected) {
  const stream = new Blob([bytes]).stream().pipeThrough(new DecompressionStream("deflate-raw"));
  const reader = stream.getReader();
  const parts = [];
  let size = 0;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) return join(parts);
      size += value.length;
      if (size > expected) throw new Error("ZIP expanded beyond its declared size.");
      parts.push(value);
    }
  } finally {
    await reader.cancel();
  }
}

/** Imports stored or deflated ZIPs atomically, validating paths, sizes, UTF-8, and checksums. */
export async function importWorkspace(bytes) {
  if (bytes.length > archiveLimit) throw new Error("ZIP exceeds 16 MiB.");
  try {
    return await readArchive(bytes);
  } catch (error) {
    throw new Error(`Cannot import ZIP: ${error.message}`);
  }
}

function readDirectory(view) {
  let end = view.byteLength - 22;
  while (end >= Math.max(0, view.byteLength - 65557)) {
    if (view.getUint32(end, true) === 0x06054b50
      && end + 22 + view.getUint16(end + 20, true) === view.byteLength) break;
    end--;
  }
  if (end < 0 || view.byteLength - end > 65557) throw new Error("Missing ZIP directory.");
  const count = view.getUint16(end + 10, true);
  const start = view.getUint32(end + 16, true);
  if (view.getUint16(end + 4, true) || view.getUint16(end + 6, true)
    || view.getUint16(end + 8, true) !== count || !count || count > entryLimit
    || start + view.getUint32(end + 12, true) !== end) throw new Error("Unsupported ZIP directory.");
  return { start, end, count };
}

function readEntry(archive, offset) {
  const { bytes, view, directory } = archive;
  if (offset + 46 > directory.end || view.getUint32(offset, true) !== 0x02014b50) {
    throw new Error("Invalid ZIP entry.");
  }
  const flags = view.getUint16(offset + 8, true);
  const method = view.getUint16(offset + 10, true);
  const nameLength = view.getUint16(offset + 28, true);
  const next = offset + 46 + nameLength + view.getUint16(offset + 30, true) + view.getUint16(offset + 32, true);
  if (next > directory.end || flags & ~0x80e || ![0, 8].includes(method) || view.getUint16(offset + 34, true)) {
    throw new Error("Unsupported ZIP entry.");
  }
  return { method, next, path: decoder.decode(bytes.subarray(offset + 46, offset + 46 + nameLength)),
    checksum: view.getUint32(offset + 16, true), size: view.getUint32(offset + 20, true),
    unpacked: view.getUint32(offset + 24, true), local: view.getUint32(offset + 42, true) };
}

async function readData(archive, entry) {
  const { bytes, view, directory } = archive;
  const { local, size, method, unpacked, checksum } = entry;
  if (local + 30 > directory.start || view.getUint32(local, true) !== 0x04034b50) {
    throw new Error("Invalid ZIP local header.");
  }
  const start = local + 30 + view.getUint16(local + 26, true) + view.getUint16(local + 28, true);
  if (start + size > directory.start) throw new Error("Truncated ZIP data.");
  let data = bytes.subarray(start, start + size);
  if (method === 8) data = await inflate(data, unpacked);
  if (data.length !== unpacked || crc32(data) !== checksum) throw new Error("ZIP checksum or size mismatch.");
  return data;
}

function restoreFile(workspace, path, text) {
  if (path === "rules.rspot") workspace.definition = text;
  else if (path.startsWith("files/")) addFile(workspace, path.slice(6), text);
  else if (path.endsWith(".rspot")) addDefinition(workspace, { path, text }, false);
  else throw new Error("ZIP must contain .rspot definitions and source files under files/.");
}

async function readArchive(bytes) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const directory = readDirectory(view);
  const archive = { bytes, view, directory };
  const workspace = { definition: null, files: [] };
  const paths = new Set();
  let offset = directory.start;
  let expanded = 0;
  for (let index = 0; index < directory.count; index++) {
    const entry = readEntry(archive, offset);
    expanded += entry.unpacked;
    if (expanded > archiveLimit) throw new Error("ZIP expanded size exceeds 16 MiB.");
    const isDirectory = entry.path.endsWith("/");
    const path = normalizePath(isDirectory ? entry.path.slice(0, -1) : entry.path);
    if (paths.has(path)) throw new Error(`Duplicate ZIP path: ${path}`);
    paths.add(path);
    const data = await readData(archive, entry);
    if (!isDirectory) restoreFile(workspace, path, decoder.decode(data));
    offset = entry.next;
  }
  if (offset !== directory.end || workspace.definition === null) throw new Error("ZIP requires rules.rspot.");
  return workspace;
}
