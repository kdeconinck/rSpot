// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Pure local search ranking shared by the browser bundle and behavior tests. */
/** Rank section records by title and content, requiring every query term to appear. */
export function searchDocumentation(records, query) {
  const terms = query.toLowerCase().trim().split(/\s+/).filter(Boolean);
  if (!terms.length) return [];
  return records.map(record => {
    const title = `${record.title} ${record.page}`.toLowerCase();
    const text = record.text.toLowerCase();
    const score = terms.reduce((sum, term) => sum + (title.includes(term) ? 5 : text.includes(term) ? 1 : 0), 0);
    return { ...record, score, matches: terms.every(term => title.includes(term) || text.includes(term)) };
  }).filter(record => record.matches).sort((a, b) => b.score - a.score).slice(0, 12);
}
