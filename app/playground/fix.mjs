// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Non-overlapping UTF-8 edit application and cycle-safe multi-pass autofix runner for the playground. */
import { runOperation } from "./workspace.mjs";

const MAX_FIX_PASSES = 10;

function editsOverlap(first, second) {
  if (first.span.start === second.span.start && first.span.end === second.span.end) return true;
  return second.span.start < first.span.end;
}

/** Applies non-overlapping UTF-8 byte-span edits to source text in a single pass. */
export function applyEdits(source, edits) {
  const encoder = new TextEncoder();
  const decoder = new TextDecoder("utf-8", { fatal: true });
  const bytes = encoder.encode(source);
  const valid = edits.filter(edit => edit?.span && typeof edit.replacement === "string"
    && edit.span.start >= 0 && edit.span.end >= edit.span.start && edit.span.end <= bytes.length)
    .filter(edit => decoder.decode(bytes.subarray(edit.span.start, edit.span.end)) !== edit.replacement)
    .sort((a, b) => a.span.start - b.span.start || a.span.end - b.span.end);
  const accepted = [];
  let conflicts = 0;
  for (const edit of valid) {
    const prev = accepted.at(-1);
    if (prev && editsOverlap(prev, edit)) {
      conflicts++;
      continue;
    }
    accepted.push(edit);
  }
  if (!accepted.length) return { content: source, applied: 0, conflicts };
  const parts = [];
  let cursor = 0;
  for (const edit of accepted) {
    parts.push(bytes.subarray(cursor, edit.span.start));
    parts.push(encoder.encode(edit.replacement));
    cursor = edit.span.end;
  }
  parts.push(bytes.subarray(cursor));
  const total = parts.reduce((sum, part) => sum + part.length, 0);
  const output = new Uint8Array(total);
  let offset = 0;
  for (const part of parts) {
    output.set(part, offset);
    offset += part.length;
  }
  return { content: decoder.decode(output), applied: accepted.length, conflicts };
}

/** Applies a single diagnostic fix directly to its matching workspace file. */
export function applySingleFix(workspace, diagnostic) {
  if (!diagnostic?.fix || !diagnostic.path) return { changed: false, applied: 0 };
  const file = workspace.files.find(item => item.path === diagnostic.path);
  if (!file) return { changed: false, applied: 0 };
  const result = applyEdits(file.text, [diagnostic.fix]);
  if (!result.applied || result.content === file.text) return { changed: false, applied: 0 };
  file.text = result.content;
  return { changed: true, applied: result.applied, path: file.path };
}

/** Runs multi-pass cycle-safe autofix across the workspace using the compiled engine. */
export async function applyAllFixes(engine, workspace, maxPasses = MAX_FIX_PASSES) {
  const originals = new Map(workspace.files.map(file => [file.path, file.text]));
  const working = {
    definition: workspace.definition,
    definitions: workspace.definitions?.map(item => ({ ...item })),
    files: workspace.files.map(item => ({ ...item })),
  };
  const byPath = new Map(working.files.map(file => [file.path, file]));
  const seen = new Map(working.files.map(file => [file.path, new Set([file.text])]));
  const appliedByPath = new Map();
  const rolledBack = new Set();
  const limit = Math.max(1, maxPasses);
  let passes = 0;
  let remaining = 0;

  for (let pass = 1; pass <= limit; pass++) {
    passes = pass;
    const response = await runOperation(engine, "analyze", working, 0);
    if (!response.ok) return { ok: false, errors: response.errors };
    const grouped = new Map();
    for (const item of response.result) {
      if (!item.fix || !item.path || rolledBack.has(item.path)) continue;
      if (!grouped.has(item.path)) grouped.set(item.path, []);
      grouped.get(item.path).push(item.fix);
    }
    if (!grouped.size) {
      remaining = 0;
      break;
    }
    let changedThisPass = false;
    for (const [path, edits] of grouped) {
      const file = byPath.get(path);
      if (!file) continue;
      const result = applyEdits(file.text, edits);
      if (!result.applied || result.content === file.text) continue;
      const history = seen.get(path);
      if (history.has(result.content)) {
        file.text = originals.get(path);
        rolledBack.add(path);
        appliedByPath.delete(path);
        continue;
      }
      history.add(result.content);
      file.text = result.content;
      appliedByPath.set(path, (appliedByPath.get(path) ?? 0) + result.applied);
      changedThisPass = true;
    }
    remaining = grouped.size;
    if (!changedThisPass) break;
    if (pass === limit) {
      const check = await runOperation(engine, "analyze", working, 0);
      const pending = check.ok ? check.result.filter(item => item.fix && item.path && !rolledBack.has(item.path)) : [];
      remaining = pending.length;
    }
  }

  let filesUpdated = 0;
  let appliedCount = 0;
  for (const file of workspace.files) {
    const next = byPath.get(file.path).text;
    if (next !== file.text) {
      file.text = next;
      filesUpdated++;
      appliedCount += appliedByPath.get(file.path) ?? 0;
    }
  }
  return {
    ok: true,
    filesUpdated,
    appliedCount,
    passes,
    cycles: [...rolledBack],
    maxPassesReached: remaining > 0 && filesUpdated > 0 && passes >= limit,
  };
}
