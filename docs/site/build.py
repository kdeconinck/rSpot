# ======================================================================================================================
# == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
# == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
# ======================================================================================================================
"""Build the documentation and bundle the playground into a portable GitHub Pages site."""
import argparse
import html
import json
from pathlib import Path
import re
import shutil
from urllib.parse import urlsplit
from markdown_it import MarkdownIt

ROOT = Path(__file__).resolve().parents[2]
SITE = Path(__file__).resolve().parent
PAGES = json.loads((SITE / 'pages.json').read_text())
ORIGIN = 'https://kdeconinck.github.io/rSpot'
REPOSITORY = 'https://github.com/kdeconinck/rSpot'


def slugify(text):
    """Produce stable, readable anchors from heading text."""
    return re.sub(r'[^a-z0-9]+', '-', text.lower()).strip('-') or 'section'


def page_path(page):
    """Return the output file for a navigation entry."""
    return Path(page['slug']) / 'index.html'


def relative_root(page):
    """Keep every static asset and local link valid below a project-site prefix."""
    return '../' if page['slug'] else './'


def include_examples(source):
    """Expand complete downloadable examples directly into their explanatory pages."""
    def include(match):
        path = match[1]
        text = (SITE / 'examples' / path).read_text()
        if text.startswith('// ===='):
            text = '\n'.join(text.splitlines()[4:]) + '\n'
        language = 'rspot' if path.endswith('.rspot') else 'text'
        return f'```{language}\n{text.rstrip()}\n```'
    return re.sub(r'^\{\{example:([\w/.-]+)\}\}$', include, source, flags=re.MULTILINE)


def highlighted(code, language):
    """Color small code samples without shipping a runtime syntax-highlighting library."""
    if language not in {'rspot', 'js', 'javascript', 'sh', 'yaml', 'json', 'csharp'}:
        return html.escape(code)
    pattern = r'("(?:\\.|[^"\\])*"|\x27(?:\\.|[^\x27\\])*\x27|//[^\n]*|\b[A-Za-z_]+\b|\b\d+\b)'
    keywords = set(('source from excluding ignore comments strings except preset token pattern fact match '
                    'warn error info forbid where message why for each in unique by require matching on '
                    'contains does not contain test file expect none import const let await if throw new '
                    'return true false as').split())
    result, start = [], 0
    for match in re.finditer(pattern, code):
        result.append(html.escape(code[start:match.start()]))
        value = match[0]
        kind = ('string' if value[0] in '\"\x27' else 'comment' if value.startswith('//') else
                'keyword' if value in keywords else 'number' if value.isdigit() else '')
        escaped = html.escape(value)
        result.append(f'<span class="syntax-{kind}">{escaped}</span>' if kind else escaped)
        start = match.end()
    result.append(html.escape(code[start:]))
    return ''.join(result)


def render_markdown(source, page):
    """Render safe Markdown, local links, copyable code, and a linked heading outline."""
    md = MarkdownIt('commonmark', {'html': False}).enable('table')
    headings, anchors = [], set()
    prefix = relative_root(page)

    def heading(tokens, index, options, env):
        text = tokens[index + 1].content
        anchor, suffix = slugify(text), 2
        original = anchor
        while anchor in anchors:
            anchor, suffix = f'{original}-{suffix}', suffix + 1
        anchors.add(anchor)
        tokens[index].attrSet('id', anchor)
        if tokens[index].tag in {'h2', 'h3'}:
            headings.append((tokens[index].tag, anchor, text))
        return md.renderer.renderToken(tokens, index, options, env)

    def link(tokens, index, options, env):
        href = tokens[index].attrGet('href') or ''
        target = urlsplit(href)
        if not target.scheme and target.path.endswith('.md'):
            slug = Path(target.path).stem
            slug = '' if slug == 'index' else slug
            if slug not in {item['slug'] for item in PAGES}:
                raise ValueError(f'Unknown documentation page: {href}')
            href = prefix + (slug + '/' if slug else '')
            if target.fragment:
                href += '#' + target.fragment
        elif href.startswith(('playground/', 'downloads/')):
            href = prefix + href
        tokens[index].attrSet('href', href)
        return md.renderer.renderToken(tokens, index, options, env)

    def fence(tokens, index, options, env):
        token = tokens[index]
        language = token.info.strip() or 'text'
        label = html.escape(language)
        return (f'<div class="code-block"><div class="code-toolbar"><span>{label}</span>'
                '<button type="button" class="copy-code" aria-label="Copy code">Copy</button></div>'
                f'<pre><code class="language-{label}">{highlighted(token.content, language)}</code></pre></div>\n')

    def image(tokens, index, options, env):
        src = tokens[index].attrGet('src') or ''
        if src.startswith('../assets/'):
            tokens[index].attrSet('src', prefix + src.removeprefix('../'))
        tokens[index].attrSet('decoding', 'async')
        if 'debugger-' in src:
            tokens[index].attrSet('loading', 'lazy')
            tokens[index].attrSet('width', '1440')
            tokens[index].attrSet('height', '1000')
        return md.renderer.image(tokens, index, options, env)

    md.renderer.rules.update(heading_open=heading, link_open=link, fence=fence, image=image)
    md.renderer.rules['table_open'] = lambda *args: '<div class="table-scroll"><table>\n'
    md.renderer.rules['table_close'] = lambda *args: '</table></div>\n'
    content = md.render(include_examples(source))
    return content, headings


def navigation(page):
    """Render the same ordered learning path on every page."""
    result, group = [], None
    for item in PAGES:
        if item['group'] != group:
            if group:
                result.append('</ul>')
            group = item['group']
            result.append(f'<p class="nav-label">{group}</p><ul>')
        href = relative_root(page) + (item['slug'] + '/' if item['slug'] else '')
        current = ' aria-current="page"' if item == page else ''
        result.append(f'<li><a href="{href}"{current}>{item["title"]}</a></li>')
    return ''.join(result) + '</ul>'


def pagination(page):
    """Link adjacent lessons while preserving the navigation order."""
    index = PAGES.index(page)
    result = []
    for offset, label in [(-1, 'Previous'), (1, 'Next')]:
        if 0 <= index + offset < len(PAGES):
            item = PAGES[index + offset]
            href = relative_root(page) + (item['slug'] + '/' if item['slug'] else '')
            result.append(f'<a href="{href}"><span>{label}</span><strong>{item["title"]} →</strong></a>')
    return ''.join(result)


def search_records(source, page):
    """Index sections, not only page titles, so terminology leads to the relevant explanation."""
    source = include_examples(source)
    chunks = re.split(r'^#{2,3} (.+)$', source, flags=re.MULTILINE)
    sections = [(page['title'], chunks[0], '')]
    sections.extend((chunks[i], chunks[i + 1], slugify(chunks[i])) for i in range(1, len(chunks), 2))
    records = []
    for title, body, anchor in sections:
        text = re.sub(r'```.*?```', '', body, flags=re.DOTALL)
        text = re.sub(r'\[([^]]+)\]\([^)]+\)', r'\1', text)
        text = re.sub(r'[`*#>|]', '', text)
        text = re.sub(r'\s+', ' ', text).strip()
        href = (page['slug'] + '/' if page['slug'] else './') + ('#' + anchor if anchor else '')
        records.append(dict(title=title, page=page['title'], href=href, text=text))
    return records


def build(output, origin=ORIGIN, wasm_path=None):
    """Generate ready-to-host HTML, search data, downloads, and a working browser playground."""
    slugs = [page['slug'] for page in PAGES]
    if len(slugs) != len(set(slugs)) or any(slug in {'assets', 'downloads', 'playground'} for slug in slugs):
        raise ValueError('Documentation paths must be unique and cannot replace bundled assets or the playground.')
    playground = ROOT / 'app/playground/dist'
    if not (playground / 'playground.js').exists():
        raise ValueError('Build the WASM playground first; see docs/site/README.md.')
    if output.resolve() in {ROOT.resolve(), SITE.resolve()} or output.resolve() in SITE.resolve().parents:
        raise ValueError('Choose a dedicated output directory.')
    output.mkdir(parents=True, exist_ok=True)
    shutil.copytree(SITE / 'static', output / 'assets', dirs_exist_ok=True)
    shutil.copyfile(ROOT / 'assets/banner.webp', output / 'assets/banner.webp')
    shutil.copyfile(ROOT / 'app/playground/favicon.svg', output / 'assets/favicon.svg')
    shutil.copytree(SITE / 'examples', output / 'downloads', dirs_exist_ok=True)
    (output / 'playground').mkdir(exist_ok=True)
    for name in ['index.html', 'style.css', 'playground.js', 'favicon.svg']:
        shutil.copyfile(playground / name, output / 'playground' / name)
    binary = wasm_path or ROOT / 'app/target/wasm32-unknown-unknown/release/rspot_wasm.wasm'
    shutil.copyfile(binary, output / 'downloads/rspot_wasm.wasm')
    shutil.copyfile(ROOT / 'app/crates/rspot-wasm/browser.mjs', output / 'downloads/browser.mjs')
    search = (SITE / 'static/search.mjs').read_text().replace('export function ', 'function ')
    script = (SITE / 'static/site.js').read_text()
    (output / 'assets/site.js').write_text(search + '\n' + script)
    template = (SITE / 'template.html').read_text()
    records, urls = [], []
    for page in PAGES:
        filename = (page['slug'] or 'index') + '.md'
        source = (SITE / 'content' / filename).read_text()
        content, headings = render_markdown(source, page)
        prefix = relative_root(page)
        toc = ''.join(f'<a class="toc-{level}" href="#{anchor}">{html.escape(text)}</a>'
                      for level, anchor, text in headings)
        values = dict(title=html.escape(page['title']), description=html.escape(page['description']),
                      group=page['group'], prefix=prefix, content=content, navigation=navigation(page), toc=toc,
                      social_image=html.escape(origin.rstrip('/') + '/assets/banner.webp'),
                      pagination=pagination(page), canonical=origin.rstrip('/') + '/' + page['slug'] +
                      ('/' if page['slug'] else ''), edit=f'{REPOSITORY}/edit/main/docs/site/content/{filename}',
                      reading=str(max(1, len(source.split()) // 200)), home=' home' if not page['slug'] else '')
        document = re.sub(r'\{\{(\w+)\}\}', lambda match: values[match[1]], template)
        target = output / page_path(page)
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(document)
        records.extend(search_records(source, page))
        urls.append(values['canonical'])
    (output / 'assets/search-index.js').write_text('globalThis.RSPOT_SEARCH = ' + json.dumps(records, indent=2) + ';\n')
    (output / '.nojekyll').touch()
    (output / 'sitemap.xml').write_text('<?xml version="1.0" encoding="UTF-8"?>\n' +
        '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n' +
        ''.join(f'<url><loc>{html.escape(url)}</loc></url>\n' for url in urls) + '</urlset>\n')
    (output / 'robots.txt').write_text(f'User-agent: *\nAllow: /\nSitemap: {origin.rstrip("/")}/sitemap.xml\n')
    print(f'Built {len(PAGES)} documentation pages and the playground in {output}')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, default=ROOT / 'docs/dist')
    parser.add_argument('--origin', default=ORIGIN, help='Canonical URL including the project path.')
    parser.add_argument('--wasm', type=Path, help='Compiled engine path for a custom Cargo target directory.')
    arguments = parser.parse_args()
    build(arguments.output, arguments.origin, arguments.wasm)
