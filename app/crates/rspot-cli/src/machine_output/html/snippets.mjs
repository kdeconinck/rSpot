// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Numbered source lines and exclusive match highlights for SARIF snippets and column conventions. */
function unitLength(text, kind) {
  return kind === "unicodeCodePoints" ? Array.from(text).length : text.length;
}

function stringOffset(text, units, kind) {
  return kind === "unicodeCodePoints" ? Array.from(text).slice(0, units).join("").length : units;
}

function highlightedLine(text, index, location) {
  const snippet = location.snippet;
  const number = snippet.line === null ? null : snippet.line + index;
  const plain = { number, before: text, highlight: "", after: "", insertion: false };
  if (snippet.exact) return { number, before: "", highlight: text, after: "", insertion: text.length === 0 };
  const endLine = location.endLine ?? location.line;
  if (number === null || location.line === null || number < location.line || number > endLine) return plain;
  const length = unitLength(text, snippet.columnKind);
  const offset = index === 0 ? snippet.column - 1 : 0;
  const from = number === location.line ? (location.column ?? 1) - 1 - offset : 0;
  const to = number === endLine && location.endColumn !== null ? location.endColumn - 1 - offset : length;
  if (from > length || to < 0 || to < from) return plain;
  const start = stringOffset(text, Math.max(0, from), snippet.columnKind);
  const end = stringOffset(text, Math.min(length, to), snippet.columnKind);
  const insertion = number === location.line && location.line === endLine
    && location.column !== null && location.column === location.endColumn;
  return { number, before: text.slice(0, start), highlight: text.slice(start, end), after: text.slice(end), insertion };
}

/** Splits available source text into lines without fetching artifacts or interpreting source as markup. */
export function snippetLines(location) {
  if (!location.snippet) return [];
  const lines = location.snippet.text.split(/\r\n|\n|\r/);
  if (lines.length > 1 && lines.at(-1) === "") lines.pop();
  return lines.map((text, index) => highlightedLine(text, index, location));
}
