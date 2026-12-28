// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Browser acceptance checks for the documentation, served under the real project-site prefix. */
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { readFile, mkdir } from 'node:fs/promises';
import { resolve, extname, sep } from 'node:path';
import { pathToFileURL } from 'node:url';
import { after, test } from 'node:test';
import { exportWorkspace } from '../../../app/playground/archive.mjs';

const output = resolve('docs/dist');
const types = { '.html': 'text/html', '.css': 'text/css', '.js': 'text/javascript',
  '.svg': 'image/svg+xml', '.webp': 'image/webp' };
const server = createServer(async (request, response) => {
  try {
    const path = decodeURIComponent(new URL(request.url, 'http://localhost').pathname);
    if (!path.startsWith('/rSpot/')) throw new Error('Missing project prefix.');
    const target = resolve(output, '.' + path.slice('/rSpot'.length), path.endsWith('/') ? 'index.html' : '');
    if (!target.startsWith(output + sep)) throw new Error('Path escapes output.');
    response.setHeader('Content-Type', types[extname(target)] || 'application/octet-stream');
    response.end(await readFile(target));
  } catch { response.writeHead(404); response.end('Not found'); }
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
const base = `http://127.0.0.1:${server.address().port}/rSpot/`;
const provider = process.argv[2] ? pathToFileURL(resolve(process.argv[2])).href : 'playwright';
const { chromium } = await import(provider);
const browser = await chromium.launch({ headless: true });
after(async () => { await browser.close(); await new Promise(resolve => server.close(resolve)); });

async function openPage(t, slug = '', width = 1440) {
  const context = await browser.newContext({ viewport: { width, height: 1000 }, reducedMotion: 'reduce',
    permissions: ['clipboard-read', 'clipboard-write'] });
  t.after(() => context.close());
  await context.route('**/*', route => route.request().url().startsWith(base) ? route.continue() : route.abort());
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  t.after(() => assert.deepEqual(errors, [], 'Browser script errors.'));
  await page.goto(base + slug);
  return page;
}

test('open_project_site_renders_banner_and_current_navigation', async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  const image = await page.locator('article img').evaluate(image => image.complete && image.naturalWidth > 0);
  // Assert.
  assert.ok(image && await page.locator('.sidebar [aria-current="page"]').innerText() === 'Introduction');
  if (process.env.RSPOT_DOCS_SCREENSHOTS) {
    await mkdir(process.env.RSPOT_DOCS_SCREENSHOTS, { recursive: true });
    await page.screenshot({ path: `${process.env.RSPOT_DOCS_SCREENSHOTS}/documentation.png`, fullPage: true });
  }
});

test('search_keyboard_opens_balanced_groups_lesson', async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await page.keyboard.press('Control+k');
  await page.locator('#docs-search').fill('balanced groups');
  const link = page.locator('#search-results a').filter({ hasText: 'Why balanced groups matter' });
  await link.click();
  // Assert.
  assert.equal(page.url(), base + 'debugger/#why-balanced-groups-matter');
});

test('search_empty_results_and_escape_restore_trigger_focus', async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await page.locator('.search-trigger').click();
  await page.locator('#docs-search').fill('nonexistent-qwerty');
  const empty = await page.locator('#search-status').innerText();
  await page.keyboard.press('Escape');
  await page.waitForFunction(() => document.querySelector('.search-trigger') === document.activeElement);
  // Assert.
  assert.ok(empty.startsWith('No results'));
});

test('copy_code_preserves_source_text', async t => {
  // Arrange.
  const page = await openPage(t, 'first-policy/');
  const code = page.locator('.code-block').filter({ has: page.locator('.language-rspot') }).first();
  // Act.
  await code.locator('.copy-code').click();
  const clipboard = await page.evaluate(() => navigator.clipboard.readText());
  // Assert.
  assert.equal(clipboard, await code.locator('code').textContent());
});

test('theme_choice_persists_across_document_navigation', async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await page.locator('#theme-toggle').click();
  await page.locator('.sidebar a').filter({ hasText: 'Installation' }).click();
  // Assert.
  assert.equal(await page.locator('html').getAttribute('data-theme'), 'dark');
  if (process.env.RSPOT_DOCS_SCREENSHOTS) {
    await page.screenshot({ path: `${process.env.RSPOT_DOCS_SCREENSHOTS}/documentation-dark.png`, fullPage: true });
  }
});

for (const width of [390, 768, 1280]) {
  test(`open_${width}_viewport_preserves_readable_layout`, async t => {
    // Arrange.
    const page = await openPage(t, 'debugger/', width);
    // Act.
    if (width < 800) {
      await page.locator('#menu-toggle').click();
      await page.locator('.sidebar a').filter({ hasText: 'Your first policy' }).click();
    }
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth > innerWidth);
    // Assert.
    assert.equal(overflow, false);
    if (process.env.RSPOT_DOCS_SCREENSHOTS) {
      await page.screenshot({ path: `${process.env.RSPOT_DOCS_SCREENSHOTS}/documentation-${width}.png` });
    }
  });
}

test('open_bundled_playground_runs_real_engine', async t => {
  // Arrange.
  const page = await openPage(t);
  // Act.
  await page.getByRole('link', { name: 'Open playground' }).click();
  await page.waitForFunction(() => document.getElementById('status')?.textContent.startsWith('Analysis complete'));
  // Assert.
  assert.equal(await page.locator('#diagnostic-count').innerText(), '3');
});


test('debugger_downloads_reproduce_parse_and_fact_views', async t => {
  // Arrange.
  const page = await openPage(t, 'playground/');
  const input = await readFile('docs/site/examples/debugger/routes.conf', 'utf8');
  // Act.
  const counts = [];
  for (const [file, operation, badge] of [
    ['02-parse.rspot', 'parse', 'parse-count'], ['03-facts.rspot', 'inspect', 'fact-count'],
  ]) {
    const source = await readFile(`docs/site/examples/debugger/${file}`, 'utf8');
    const definition = source.split('\n').slice(4).join('\n');
    const workspace = { definition, files: [{ path: 'routes.conf', text: input }] };
    await page.locator('#archive').setInputFiles({ name: 'route-lab.zip', mimeType: 'application/zip',
      buffer: Buffer.from(exportWorkspace(workspace)) });
    await page.waitForFunction(() => document.getElementById('file-label').textContent === 'routes.conf');
    await page.locator(`[data-operation="${operation}"]`).click();
    await page.waitForFunction(() => document.getElementById('status').textContent.startsWith('Analysis complete'));
    counts.push(await page.locator(`#${badge}`).innerText());
    if (process.env.RSPOT_DOCS_SCREENSHOTS) {
      await page.screenshot({ path: `${process.env.RSPOT_DOCS_SCREENSHOTS}/debugger-${operation}.png` });
    }
  }
  // Assert.
  assert.deepEqual(counts, ['1', '2']);
});
