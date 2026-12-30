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
TUTORIAL_GROUP = 'Master Tutorial: ShipGuard'

SVG_OPEN = '<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" '
SVG_ATTRS = 'stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">'
ICONS = {
    'bolt': '<path d="M13 2 3 14h7l-1 8 10-12h-7z"/>',
    'shield': '<path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/><path d="m9 12 2 2 4-4"/>',
    'wrench': '<path d="M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 '
              '6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76z"/>',
    'layers': '<path d="m12 2 10 5-10 5L2 7z"/><path d="m2 17 10 5 10-5"/><path d="m2 12 10 5 10-5"/>',
    'flask': '<path d="M10 2v7.31L4.6 18.4A2 2 0 0 0 6.3 21h11.4a2 2 0 0 0 1.7-2.6L14 9.31V2"/>'
             '<path d="M8.5 2h7"/><path d="M7 16h10"/>',
    'globe': '<circle cx="12" cy="12" r="10"/><path d="M2 12h20"/>'
             '<path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z"/>',
    'terminal': '<path d="m4 17 6-6-6-6"/><path d="M12 19h8"/>',
    'book': '<path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20"/>'
            '<path d="M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2z"/>',
    'code': '<path d="m16 18 6-6-6-6"/><path d="m8 6-6 6 6 6"/>',
    'git': '<circle cx="18" cy="18" r="3"/><circle cx="6" cy="6" r="3"/>'
           '<path d="M13 6h3a2 2 0 0 1 2 2v7"/><path d="M6 9v12"/>',
    'check': '<circle cx="12" cy="12" r="10"/><path d="m9 12 2 2 4-4"/>',
    'sparkles': '<path d="m12 3-1.9 5.8a2 2 0 0 1-1.3 1.3L3 12l5.8 1.9a2 2 0 0 1 1.3 1.3L12 21l1.9-5.8'
                'a2 2 0 0 1 1.3-1.3L21 12l-5.8-1.9a2 2 0 0 1-1.3-1.3z"/>',
    'compass': '<circle cx="12" cy="12" r="10"/><path d="m16.24 7.76-2.12 6.36-6.36 2.12 2.12-6.36z"/>',
    'play': '<polygon points="6 4 20 12 6 20 6 4"/>',
    'warning': '<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3z"/>'
               '<path d="M12 9v4"/><path d="M12 17h.01"/>',
    'info': '<circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/>',
    'rocket': '<path d="m12 15-3-3a22 22 0 0 1 2-3.95A12.88 12.88 0 0 1 22 2c0 2.72-.78 7.5-6 11'
              'a22.35 22.35 0 0 1-4 2z"/><path d="M9 12H4s.55-3.03 2-4c1.62-1.08 5 0 5 0"/>'
              '<path d="M12 15v5s3.03-.55 4-2c1.08-1.62 0-5 0-5"/>',
    'puzzle': '<path d="M19.439 7.85c-.049.322.059.648.289.878l1.568 1.568c.47.47.706 1.087.706 1.704s-.235 '
              '1.233-.706 1.704l-1.611 1.611a.98.98 0 0 1-.837.276c-.47-.07-.802-.48-.968-.925a2.501 2.501 0 1 '
              '0-3.214 3.214c.446.166.855.497.925.968a.979.979 0 0 1-.276.837l-1.61 1.61a2.404 2.404 0 0 1-1.705 '
              '.707 2.402 2.402 0 0 1-1.704-.706l-1.568-1.568a1.026 1.026 0 0 0-.877-.29c-.493.074-.84.504-1.02 '
              '.968a2.5 2.5 0 1 1-3.237-3.237c.464-.18.894-.527.967-1.02a1.026 1.026 0 0 0-.289-.877l-1.568-1.568'
              'A2.402 2.402 0 0 1 1.998 12c0-.617.236-1.234.706-1.704L4.23 8.77c.24-.24.581-.353.917-.303.515.077'
              '.877.528 1.073 1.01a2.5 2.5 0 1 0 3.259-3.259c-.482-.196-.933-.558-1.01-1.073-.05-.336.062-.676'
              '.303-.917l1.525-1.525A2.402 2.402 0 0 1 12 1.998c.617 0 1.234.236 1.704.706l1.568 1.568c.23.23.556'
              '.338.877.29.493-.074.84-.504 1.02-.968a2.5 2.5 0 1 1 3.237 3.237c-.464.18-.894.527-.967 1.02Z"/>',
    'file': '<path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/>'
            '<path d="M14 2v6h6"/><path d="M16 13H8"/><path d="M16 17H8"/>',
    'target': '<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="4"/><path d="m16 8 4-4"/>',
}

CALLOUT_META = {
    'tip': ('Tip', 'sparkles'),
    'note': ('Note', 'info'),
    'warning': ('Watch out', 'warning'),
    'important': ('Important', 'bolt'),
    'checkpoint': ('Checkpoint', 'check'),
    'playground': ('Try it live', 'play'),
}

LANG_KEYWORDS = {
    'rspot': set(('source from excluding ignore comments strings except preset token pattern fact match '
                  'warn error info forbid where message why for each in unique by require matching on '
                  'contains does not contain test file expect none import define files per any report '
                  'fix delete before after with within same line as adjacent to unless group derive join '
                  'left transitive max depth union tags followed preceded all exists true false').split()),
    'csharp': set(('public private protected internal class struct record interface enum namespace using '
                   'return var const readonly static async await new if else for foreach while switch case '
                   'true false null void string int bool Task').split()),
    'python': set(('def class return import from as if elif else for while in not and or True False None '
                   'with try except finally raise async await pass lambda').split()),
    'js': set(('import export from const let var function return async await if else for of in new throw '
               'try catch true false null undefined class extends').split()),
    'sh': set(('rspot docker cargo rustup python3 node git cd tar sha256sum export echo run').split()),
    'yaml': set(('name on jobs runs-on steps uses with run if env permissions contents pages id-token '
                 'environment working-directory true false').split()),
    'rego': set(('package import as default allow deny if in some every not contains with true false').split()),
    'hcl': set(('resource variable output locals module provider data for_each count true false').split()),
}
LANG_BUILTINS = set(('ident int str doc_comment newline parens braces brackets count sum lookup format '
                     'resolve item item_count has_comment line_indent next_indent').split())
LANG_LABELS = {
    'rspot': 'rSpot', 'sh': 'Shell', 'bash': 'Shell', 'js': 'JavaScript', 'javascript': 'JavaScript',
    'csharp': 'C#', 'cs': 'C#', 'python': 'Python', 'py': 'Python', 'yaml': 'YAML', 'json': 'JSON',
    'rego': 'Rego', 'hcl': 'Terraform', 'terraform': 'Terraform', 'diff': 'Diff', 'text': 'Text',
    'toml': 'TOML', 'output': 'Output',
}
SEVERITY_WORDS = {'error', 'warn', 'info'}


def icon_svg(name):
    """Return a crisp inline SVG icon with no external assets."""
    body = ICONS.get(name, ICONS['sparkles'])
    return f'{SVG_OPEN}{SVG_ATTRS}{body}</svg>'


def slugify(text):
    """Produce stable, readable anchors from heading text."""
    return re.sub(r'[^a-z0-9]+', '-', text.lower()).strip('-') or 'section'


def page_path(page):
    """Return the output file for a navigation entry."""
    return Path(page['slug']) / 'index.html'


def relative_root(page):
    """Keep every static asset and local link valid below a project-site prefix."""
    return '../' if page['slug'] else './'


def parse_attrs(text):
    """Parse simple key="value" or bare word attributes on directive lines."""
    attrs = {}
    for match in re.finditer(r'(\w+)=(?:"([^"]*)"|(\S+))', text):
        attrs[match[1]] = match[2] if match[2] is not None else match[3]
    return attrs


def resolve_local_href(href, page):
    """Resolve internal markdown, playground, and download links relative to page."""
    target = urlsplit(href)
    prefix = relative_root(page)
    if not target.scheme and target.path.endswith('.md'):
        slug = Path(target.path).stem
        slug = '' if slug == 'index' else slug
        if slug not in {item['slug'] for item in PAGES}:
            raise ValueError(f'Unknown documentation page: {href}')
        resolved = prefix + (slug + '/' if slug else '')
        return resolved + ('#' + target.fragment if target.fragment else '')
    if href.startswith(('playground/', 'downloads/')):
        return prefix + href
    return href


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


def highlight_string(value, language):
    """Highlight interpolation placeholders inside rSpot strings while preserving text."""
    escaped = html.escape(value)
    if language != 'rspot':
        return f'<span class="syntax-string">{escaped}</span>'
    parts = re.sub(r'(\{\{|\}\}|\{[A-Za-z0-9_.(),"\'\s-]+\})',
                   r'<span class="syntax-interp">\1</span>', escaped)
    return f'<span class="syntax-string">{parts}</span>'


def highlighted(code, language):
    """Color code samples without shipping a runtime syntax-highlighting library."""
    lang = {'cs': 'csharp', 'py': 'python', 'javascript': 'js', 'bash': 'sh', 'terraform': 'hcl'}.get(
        language, language)
    if lang == 'diff':
        lines = []
        for line in code.splitlines(keepends=True):
            esc = html.escape(line)
            if line.startswith('+') and not line.startswith('+++'):
                lines.append(f'<span class="diff-add">{esc}</span>')
            elif line.startswith('-') and not line.startswith('---'):
                lines.append(f'<span class="diff-del">{esc}</span>')
            elif line.startswith('@@'):
                lines.append(f'<span class="syntax-comment">{esc}</span>')
            else:
                lines.append(esc)
        return ''.join(lines)
    if lang not in LANG_KEYWORDS and lang != 'json':
        return html.escape(code)
    keywords = LANG_KEYWORDS.get(lang, {'true', 'false', 'null'})
    comment_re = r'#[^\n]*' if lang in {'python', 'sh', 'yaml', 'rego', 'hcl'} else r'//[^\n]*'
    pattern = (r'("""[\s\S]*?"""|"(?:\\.|[^"\\])*"|\'(?:\\.|[^\'\\])*\'|'
               + comment_re + r'|\b[A-Za-z_][A-Za-z0-9_]*\b|\b\d+\b)')
    result, start = [], 0
    for match in re.finditer(pattern, code):
        result.append(html.escape(code[start:match.start()]))
        value = match[0]
        if value[0] in '"\'':
            result.append(highlight_string(value, lang))
        elif value.startswith(('//', '#')):
            result.append(f'<span class="syntax-comment">{html.escape(value)}</span>')
        elif value.isdigit():
            result.append(f'<span class="syntax-number">{html.escape(value)}</span>')
        elif lang == 'rspot' and value in SEVERITY_WORDS:
            result.append(f'<span class="syntax-sev-{value}">{html.escape(value)}</span>')
        elif lang == 'rspot' and value in LANG_BUILTINS:
            result.append(f'<span class="syntax-builtin">{html.escape(value)}</span>')
        elif value in keywords:
            result.append(f'<span class="syntax-keyword">{html.escape(value)}</span>')
        else:
            result.append(html.escape(value))
        start = match.end()
    result.append(html.escape(code[start:]))
    return ''.join(result)


def make_markdown(page, anchors, headings):
    """Build a safe MarkdownIt instance with local link resolution and styled fences."""
    md = MarkdownIt('commonmark', {'html': False}).enable('table')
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

    def heading_close(tokens, index, options, env):
        tag = tokens[index].tag
        if tag in {'h2', 'h3'}:
            anchor = ''
            for i in range(index - 1, -1, -1):
                if tokens[i].type == 'heading_open':
                    anchor = tokens[i].attrGet('id') or ''
                    break
            if anchor:
                return (f' <a class="heading-anchor" href="#{anchor}" '
                        f'aria-label="Link to this section">#</a></{tag}>\n')
        return md.renderer.renderToken(tokens, index, options, env)

    def link(tokens, index, options, env):
        href = resolve_local_href(tokens[index].attrGet('href') or '', page)
        tokens[index].attrSet('href', href)
        return md.renderer.renderToken(tokens, index, options, env)

    def fence(tokens, index, options, env):
        token = tokens[index]
        info = token.info.strip()
        language = (info.split()[0] if info else 'text').lower()
        attrs = parse_attrs(info[len(language):])
        label = html.escape(LANG_LABELS.get(language, language.upper() if len(language) <= 4 else language))
        title = attrs.get('title', '')
        title_html = f'<span class="code-title">{html.escape(title)}</span>' if title else ''
        pg = attrs.get('playground', '')
        pg_html = ''
        if pg:
            pg_url = f'{prefix}playground/?example={html.escape(pg)}'
            pg_html = f'<a class="code-playground" href="{pg_url}">Try live ↗</a>'
        lang_cls = html.escape(language)
        return (f'<div class="code-block" data-lang="{lang_cls}">'
                f'<div class="code-toolbar"><div class="code-meta">'
                f'<span class="code-lang"><span class="lang-dot"></span>{label}</span>{title_html}</div>'
                f'<div class="code-actions">{pg_html}'
                '<button type="button" class="copy-code" aria-label="Copy code">Copy</button></div></div>'
                f'<pre><code class="language-{lang_cls}">{highlighted(token.content, language)}</code></pre></div>\n')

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

    md.renderer.rules.update(
        heading_open=heading, heading_close=heading_close, link_open=link, fence=fence, image=image,
        table_open=lambda *a: '<div class="table-scroll"><table>\n',
        table_close=lambda *a: '</table></div>\n',
    )
    return md


def extract_directive_blocks(source, page, anchors, headings):
    """Replace safe build-time ::: blocks with opaque tokens rendered after CommonMark."""
    blocks = []
    lines = source.splitlines()
    out, i = [], 0
    md = make_markdown(page, anchors, headings)

    def render_inner(text):
        return md.render(text)

    def render_block(kind, header, body_lines):
        body = '\n'.join(body_lines).strip()
        if kind in CALLOUT_META:
            default_title, icon = CALLOUT_META[kind]
            title = html.escape(header.strip() or default_title)
            return (f'<aside class="callout callout-{kind}">'
                    f'<div class="callout-title">{icon_svg(icon)}<span>{title}</span></div>'
                    f'<div class="callout-body">{render_inner(body)}</div></aside>\n')
        if kind == 'pipeline':
            steps = []
            for raw in body_lines:
                raw = raw.strip()
                if not raw.startswith('- '):
                    continue
                parts = [part.strip() for part in raw[2:].split('|')]
                name = html.escape(parts[0])
                desc = md.renderInline(parts[1]) if len(parts) > 1 else ''
                cmd = md.renderInline(parts[2]) if len(parts) > 2 else ''
                steps.append(f'<div class="pipeline-step"><span class="pipeline-index">'
                             f'{len(steps) + 1}</span><strong>{name}</strong>'
                             f'<p>{desc}</p><span class="pipeline-cmd">{cmd}</span></div>')
            return f'<div class="pipeline-strip">{"".join(steps)}</div>\n'
        if kind == 'compare':
            attrs = parse_attrs(header)
            left_label = html.escape(attrs.get('before', 'Before'))
            right_label = html.escape(attrs.get('after', 'After'))
            parts = re.split(r'\n---\n', body, maxsplit=1)
            left_html = render_inner(parts[0]) if parts else ''
            right_html = render_inner(parts[1]) if len(parts) > 1 else ''
            return (f'<div class="compare-grid">'
                    f'<div class="compare-pane compare-before"><span class="compare-label">'
                    f'{left_label}</span>{left_html}</div>'
                    f'<div class="compare-pane compare-after"><span class="compare-label">'
                    f'{right_label}</span>{right_html}</div></div>\n')
        if kind == 'cards':
            attrs = parse_attrs(header)
            cols = attrs.get('cols', '3')
            inner_cards = []
            j = 0
            while j < len(body_lines):
                line = body_lines[j].strip()
                if line.startswith('::: card'):
                    card_attrs = parse_attrs(line[len('::: card'):])
                    card_body = []
                    j += 1
                    while j < len(body_lines) and body_lines[j].strip() != ':::':
                        card_body.append(body_lines[j])
                        j += 1
                    href = card_attrs.get('href', '')
                    title = html.escape(card_attrs.get('title', ''))
                    badge = card_attrs.get('badge', '')
                    icon = card_attrs.get('icon', 'sparkles')
                    badge_html = f'<span class="card-badge">{html.escape(badge)}</span>' if badge else ''
                    desc_html = render_inner('\n'.join(card_body).strip())
                    head = (f'<div class="card-head"><span class="card-icon">{icon_svg(icon)}</span>'
                            f'{badge_html}</div><h3>{title}</h3>{desc_html}')
                    if href:
                        resolved = html.escape(resolve_local_href(href, page))
                        inner_cards.append(f'<a class="feature-card card-link" href="{resolved}">{head}'
                                           '<span class="card-arrow">Explore →</span></a>')
                    else:
                        inner_cards.append(f'<div class="feature-card">{head}</div>')
                j += 1
            return f'<div class="card-grid cols-{html.escape(cols)}">{"".join(inner_cards)}</div>\n'
        if kind == 'hero':
            attrs = parse_attrs(header)
            eyebrow = html.escape(attrs.get('eyebrow', ''))
            eyebrow_html = (f'<div class="hero-eyebrow"><span class="status-dot"></span>'
                            f'{eyebrow}</div>') if eyebrow else ''
            parts = re.split(r'\n---\n', body, maxsplit=1)
            left_html = render_inner(parts[0])
            right_html = f'<div class="hero-visual">{render_inner(parts[1])}</div>' if len(parts) > 1 else ''
            return (f'<section class="hero-banner"><div class="hero-copy">{eyebrow_html}{left_html}'
                    f'</div>{right_html}</section>\n')
        if kind == 'spotlight':
            attrs = parse_attrs(header)
            eyebrow = html.escape(attrs.get('eyebrow', 'Master Tutorial'))
            cta_text = html.escape(attrs.get('cta', 'Start Part 1 →'))
            cta_href = html.escape(resolve_local_href(attrs.get('href', 'tutorial-01-foundation.md'), page))
            return (f'<section class="spotlight-box"><div class="spotlight-eyebrow">{icon_svg("rocket")}'
                    f'{eyebrow}</div><div class="spotlight-body">{render_inner(body)}</div>'
                    f'<a class="button primary spotlight-cta" href="{cta_href}">{cta_text}</a></section>\n')
        return render_inner(body)

    in_fence = False
    while i < len(lines):
        line = lines[i]
        stripped = line.strip()
        if stripped.startswith('```'):
            in_fence = not in_fence
            out.append(line)
            i += 1
            continue
        match = (not in_fence) and re.match(r'^::: (\w+)(.*)$', stripped)
        if match and match[1] in {*CALLOUT_META, 'pipeline', 'compare', 'cards', 'hero', 'spotlight'}:
            kind, header = match[1], match[2]
            depth, body_lines = 1, []
            i += 1
            inner_fence = False
            while i < len(lines) and depth > 0:
                cur = lines[i]
                cur_s = cur.strip()
                if cur_s.startswith('```'):
                    inner_fence = not inner_fence
                elif not inner_fence:
                    if re.match(r'^::: \w+', cur_s):
                        depth += 1
                    elif cur_s == ':::':
                        depth -= 1
                        if depth == 0:
                            i += 1
                            break
                body_lines.append(cur)
                i += 1
            token = f'RSPOTDIRECTIVEPLACEHOLDER{len(blocks)}END'
            blocks.append((token, render_block(kind, header, body_lines)))
            out.append('')
            out.append(token)
            out.append('')
        else:
            out.append(line)
            i += 1
    return '\n'.join(out), blocks, md


def render_markdown(source, page):
    """Render safe Markdown, local links, copyable code, components, and linked outline."""
    expanded = include_examples(source)
    headings, anchors = [], set()
    preprocessed, blocks, md = extract_directive_blocks(expanded, page, anchors, headings)
    content = md.render(preprocessed)
    for token, rendered in blocks:
        content = content.replace(f'<p>{token}</p>', rendered).replace(token, rendered)
    return content, headings


def tutorial_stepper(page):
    """Render a compact chapter progress bar on every Master Tutorial page."""
    if page['group'] != TUTORIAL_GROUP:
        return ''
    chapters = [item for item in PAGES if item['group'] == TUTORIAL_GROUP]
    current_idx = chapters.index(page)
    prefix = relative_root(page)
    pills = []
    for idx, chapter in enumerate(chapters):
        href = f'{prefix}{chapter["slug"]}/'
        if idx == current_idx:
            cls = 'step-pill is-current'
        else:
            cls = 'step-pill is-done' if idx < current_idx else 'step-pill'
        title = html.escape(chapter['title'])
        pills.append(f'<a class="{cls}" href="{href}" title="{title}" aria-label="Part {idx + 1}: {title}">'
                     f'{idx + 1}</a>')
    pct = round(((current_idx + 1) / len(chapters)) * 100)
    return (f'<div class="tutorial-stepper" aria-label="Tutorial progress">'
            f'<div class="stepper-meta"><strong>ShipGuard Master Tutorial</strong>'
            f'<span>Part {current_idx + 1} of {len(chapters)}</span></div>'
            f'<div class="stepper-track" role="presentation">'
            f'<span style="width:{pct}%"></span></div>'
            f'<nav class="stepper-pills" aria-label="Tutorial chapters">{"".join(pills)}</nav></div>')


def navigation(page):
    """Render the same ordered learning path on every page."""
    result, group = [], None
    for item in PAGES:
        if item['group'] != group:
            if group:
                result.append('</ul>')
            group = item['group']
            result.append(f'<p class="nav-label">{html.escape(group)}</p><ul>')
        href = relative_root(page) + (item['slug'] + '/' if item['slug'] else '')
        current = ' aria-current="page"' if item == page else ''
        result.append(f'<li><a href="{href}"{current}>{html.escape(item["title"])}</a></li>')
    return ''.join(result) + '</ul>'


def pagination(page):
    """Link adjacent lessons while preserving the navigation order."""
    index = PAGES.index(page)
    result = []
    for offset, label, arrow in [(-1, 'Previous', '← '), (1, 'Next', ' →')]:
        if 0 <= index + offset < len(PAGES):
            item = PAGES[index + offset]
            href = relative_root(page) + (item['slug'] + '/' if item['slug'] else '')
            text = f'{arrow}{html.escape(item["title"])}' if offset < 0 else f'{html.escape(item["title"])}{arrow}'
            cls = 'page-prev' if offset < 0 else 'page-next'
            result.append(f'<a class="{cls}" href="{href}"><span>{label} · {html.escape(item["group"])}</span>'
                          f'<strong>{text}</strong></a>')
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
        text = re.sub(r'^:::.*$', '', text, flags=re.MULTILINE)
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
        values = dict(
            title=html.escape(page['title']),
            description=html.escape(page['description']),
            group=html.escape(page['group']),
            prefix=prefix,
            content=content,
            navigation=navigation(page),
            toc=toc,
            stepper=tutorial_stepper(page),
            social_image=html.escape(origin.rstrip('/') + '/assets/banner.webp'),
            pagination=pagination(page),
            canonical=origin.rstrip('/') + '/' + page['slug'] + ('/' if page['slug'] else ''),
            edit=f'{REPOSITORY}/edit/main/docs/site/content/{filename}',
            reading=str(max(1, len(source.split()) // 200)),
            home=' home' if not page['slug'] else '',
        )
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
