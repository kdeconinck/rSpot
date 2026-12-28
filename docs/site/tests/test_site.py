# ======================================================================================================================
# == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
# == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
# ======================================================================================================================
"""Verify published documentation links and executable policy examples through the public CLI."""
from html.parser import HTMLParser
import importlib.util
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch
from urllib.parse import unquote, urlsplit

SITE = Path(__file__).resolve().parents[1]
ROOT = SITE.parents[1]
OUTPUT = ROOT / 'docs/dist'
CLI = ROOT / 'app/target/release/rspot'
spec = importlib.util.spec_from_file_location('documentation_build', SITE / 'build.py')
builder = importlib.util.module_from_spec(spec)
spec.loader.exec_module(builder)


class Document(HTMLParser):
    """Collect navigable resources and IDs from generated HTML without a browser dependency."""
    def __init__(self, path):
        super().__init__()
        self.links, self.ids = [], []
        self.feed(path.read_text())

    def handle_starttag(self, tag, attributes):
        attrs = dict(attributes)
        if 'id' in attrs:
            self.ids.append(attrs['id'])
        if tag in {'a', 'link'} and 'href' in attrs:
            self.links.append(attrs['href'])
        if tag in {'img', 'script'} and 'src' in attrs:
            self.links.append(attrs['src'])


def run_cli(*arguments):
    """Invoke the documented CLI with plain output suitable for assertions."""
    return subprocess.run([str(CLI), *map(str, arguments), '--no-color'], capture_output=True, text=True)


class DocumentationTests(unittest.TestCase):
    def test_build_navigation_links_resolve_to_files_and_sections(self):
        # Arrange.
        documents = {path.resolve(): Document(path) for path in OUTPUT.rglob('*.html')}
        failures = []
        # Act.
        for path, document in documents.items():
            for href in document.links:
                url = urlsplit(href)
                if url.scheme or url.netloc:
                    continue
                target = path.parent / unquote(url.path) if url.path else path
                if target.is_dir():
                    target /= 'index.html'
                target = target.resolve()
                if not target.is_file():
                    failures.append(f'{path.relative_to(OUTPUT)}: missing {href}')
                elif url.fragment and target in documents and unquote(url.fragment) not in documents[target].ids:
                    failures.append(f'{path.relative_to(OUTPUT)}: missing anchor {href}')
        # Assert.
        self.assertEqual(failures, [])

    def test_build_search_results_link_to_real_sections(self):
        # Arrange.
        source = (OUTPUT / 'assets/search-index.js').read_text()
        records = json.loads(source.removeprefix('globalThis.RSPOT_SEARCH = ').removesuffix(';\n'))
        failures = []
        # Act.
        for record in records:
            url = urlsplit(record['href'])
            target = OUTPUT / url.path / 'index.html'
            if not target.is_file() or (url.fragment and url.fragment not in Document(target).ids):
                failures.append(record['href'])
        # Assert.
        self.assertEqual(failures, [])

    def test_build_reserved_route_preserves_bundled_playground(self):
        # Arrange.
        pages = [*builder.PAGES, dict(slug='playground')]
        # Act / Assert.
        with patch.object(builder, 'PAGES', pages), tempfile.TemporaryDirectory() as output:
            with self.assertRaisesRegex(ValueError, 'cannot replace'):
                builder.build(Path(output))

    def test_build_page_ids_remain_unique(self):
        # Arrange.
        paths = list(OUTPUT.rglob('*.html'))
        # Act.
        duplicates = [str(path) for path in paths if len(Document(path).ids) != len(set(Document(path).ids))]
        # Assert.
        self.assertEqual(duplicates, [])

    def test_build_every_navigation_page_has_canonical_project_url(self):
        # Arrange.
        pages = builder.PAGES
        # Act.
        missing = [page['title'] for page in pages if f'href="{builder.ORIGIN}/' not in
                   (OUTPUT / builder.page_path(page)).read_text()]
        # Assert.
        self.assertEqual(missing, [])

    def test_render_untrusted_html_and_code_remain_display_text(self):
        # Arrange.
        text = '<script>alert(1)</script>\n\n```rspot\n"<img src=x onerror=alert(1)>"\n```'
        # Act.
        rendered, _ = builder.render_markdown(text, builder.PAGES[0])
        # Assert.
        self.assertTrue('<script>' not in rendered and '<img src=x' not in rendered and '&lt;script&gt;' in rendered)

    def test_render_duplicate_headings_receive_distinct_anchors(self):
        # Arrange.
        text = '## Repeat\n\nOne.\n\n## Repeat\n\nTwo.'
        # Act.
        _, headings = builder.render_markdown(text, builder.PAGES[0])
        # Assert.
        self.assertEqual([heading[1] for heading in headings], ['repeat', 'repeat-2'])

    def test_render_links_work_at_root_and_nested_page(self):
        # Arrange.
        source = '[Lab](debugger.md#what-you-will-build)'
        # Act.
        paths = [builder.render_markdown(source, page)[0] for page in builder.PAGES[:2]]
        # Assert.
        self.assertTrue('href="./debugger/#what-you-will-build"' in paths[0] and
                        'href="../debugger/#what-you-will-build"' in paths[1])

    def test_run_downloaded_policy_suites_pass_inline_expectations(self):
        # Arrange.
        paths = sorted((SITE / 'examples').rglob('rules.rspot'))
        # Act.
        results = [(str(path), run_cli('test', path)) for path in paths]
        # Assert.
        self.assertEqual([(path, result.stdout, result.stderr) for path, result in results if result.returncode], [])

    def test_run_debugger_parse_stage_reports_one_public_route(self):
        # Arrange.
        folder = SITE / 'examples/debugger'
        # Act.
        result = run_cli('parse', folder / '02-parse.rspot', folder / 'routes.conf')
        # Assert.
        self.assertTrue(result.returncode == 0 and '1 match(es)' in result.stdout, result.stdout + result.stderr)

    def test_run_debugger_fact_stage_extracts_two_routes(self):
        # Arrange.
        folder = SITE / 'examples/debugger'
        # Act.
        result = run_cli('inspect', folder / '03-facts.rspot', folder / 'routes.conf')
        # Assert.
        self.assertTrue(result.returncode == 0 and '2 fact(s)' in result.stdout, result.stdout + result.stderr)

    def test_run_debugger_final_stage_reports_warning_without_failing(self):
        # Arrange.
        folder = SITE / 'examples/debugger'
        # Act.
        result = run_cli('analyze', folder / 'rules.rspot', folder, '--no-cache', '--format', 'json')
        # Assert.
        self.assertEqual((result.returncode, [item['ruleId'] for item in json.loads(result.stdout)['diagnostics']]),
                         (0, ['PUBLIC_ROUTE']))

    def test_run_dsl_sample_reports_only_unused_import(self):
        # Arrange.
        folder = SITE / 'examples/dsl'
        # Act.
        result = run_cli('analyze', folder / 'rules.rspot', folder, '--no-cache', '--format', 'json')
        # Assert.
        self.assertEqual((result.returncode, [item['ruleId'] for item in json.loads(result.stdout)['diagnostics']]),
                         (0, ['UNUSED_IMPORT']))

    def test_run_complete_policy_blocks_compile_and_pass_expectations(self):
        # Arrange.
        from markdown_it import MarkdownIt
        blocks = []
        for path in (SITE / 'content').glob('*.md'):
            for token in MarkdownIt().parse(builder.include_examples(path.read_text())):
                if token.type == 'fence' and token.info == 'rspot' and token.content.startswith('source '):
                    blocks.append((path.name, token.content))
        failures = []
        # Act.
        with tempfile.TemporaryDirectory() as temporary:
            for index, (page, content) in enumerate(blocks):
                path = Path(temporary) / f'{index}.rspot'
                path.write_text(content)
                result = run_cli('test', path)
                if result.returncode:
                    failures.append((page, result.stdout, result.stderr))
        # Assert.
        self.assertEqual(failures, [])


if __name__ == '__main__':
    unittest.main()
