// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Search behavior checks against section records and the generated documentation index. */
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { test } from 'node:test';
import { searchDocumentation } from '../static/search.mjs';

const source = await readFile(new URL('../../dist/assets/search-index.js', import.meta.url), 'utf8');
const records = JSON.parse(source.replace(/^globalThis.RSPOT_SEARCH = /, '').replace(/;\s*$/, ''));

test('search_blank_query_returns_no_results', () => {
  // Arrange.
  const query = '  ';
  // Act.
  const result = searchDocumentation(records, query);
  // Assert.
  assert.deepEqual(result, []);
});

test('search_debugger_terms_finds_the_relevant_lesson', () => {
  // Arrange.
  const query = 'balanced';
  // Act.
  const result = searchDocumentation(records, query);
  // Assert.
  assert.ok(result.some(item => item.href === 'debugger/#why-balanced-groups-matter'));
});

test('search_all_terms_requires_shared_section', () => {
  // Arrange.
  const input = [{ title: 'Imports', page: 'Guide', href: 'guide/', text: 'Unused aliases.' }];
  // Act.
  const result = searchDocumentation(input, 'unused nonexistent');
  // Assert.
  assert.deepEqual(result, []);
});

test('search_title_match_ranks_above_body_match', () => {
  // Arrange.
  const input = [
    { title: 'Other', page: 'Guide', text: 'Captures are here.' },
    { title: 'Captures', page: 'Guide', text: 'Named values.' },
  ];
  // Act.
  const result = searchDocumentation(input, 'CAPTURES');
  // Assert.
  assert.equal(result[0].title, 'Captures');
});

test('search_no_matching_terms_returns_empty_results', () => {
  // Arrange.
  const query = 'qwerty-no-such-topic';
  // Act.
  const result = searchDocumentation(records, query);
  // Assert.
  assert.deepEqual(result, []);
});
