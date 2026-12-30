// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Progressive enhancements: search, code copying, progress bar, theme toggle, mobile nav, outline tracking. */
(() => {
  const root = document.currentScript.dataset.root;
  const get = id => document.getElementById(id);
  const theme = get('theme-toggle');
  function updateThemeLabel() {
    const next = document.documentElement.dataset.theme === 'dark' ? 'light' : 'dark';
    theme.setAttribute('aria-label', `Switch to ${next} theme`);
  }
  updateThemeLabel();
  theme.addEventListener('click', () => {
    const next = document.documentElement.dataset.theme === 'dark' ? 'light' : 'dark';
    document.documentElement.dataset.theme = next;
    try { localStorage.setItem('rspot-docs-theme', next); } catch { /* Storage is optional. */ }
    updateThemeLabel();
  });
  const menu = get('menu-toggle');
  const sidebar = get('sidebar');
  function closeMenu() {
    menu.setAttribute('aria-expanded', 'false');
    sidebar.removeAttribute('data-open');
  }
  menu.addEventListener('click', () => {
    const open = menu.getAttribute('aria-expanded') !== 'true';
    menu.setAttribute('aria-expanded', String(open));
    sidebar.toggleAttribute('data-open', open);
  });
  document.addEventListener('click', event => {
    if (!sidebar.contains(event.target) && !menu.contains(event.target)) closeMenu();
  });
  document.querySelectorAll('.copy-code').forEach(button => button.addEventListener('click', async () => {
    const text = button.closest('.code-block').querySelector('code').textContent;
    try {
      await navigator.clipboard.writeText(text);
      button.textContent = 'Copied ✓';
      get('announcement').textContent = 'Code copied to clipboard.';
      setTimeout(() => { button.textContent = 'Copy'; }, 1800);
    } catch {
      const range = document.createRange();
      range.selectNodeContents(button.closest('.code-block').querySelector('code'));
      const selection = window.getSelection();
      selection.removeAllRanges();
      selection.addRange(range);
      button.textContent = 'Select & copy';
      get('announcement').textContent = 'Code selected. Press Ctrl or Command C to copy.';
    }
  }));
  const dialog = get('search-dialog');
  const input = get('docs-search');
  const results = get('search-results');
  function renderSearch() {
    const matches = searchDocumentation(globalThis.RSPOT_SEARCH || [], input.value);
    results.replaceChildren();
    get('search-status').textContent = !input.value.trim() ? 'Search guides, tutorials, concepts, and commands.' :
      matches.length ? `${matches.length} matching sections` : 'No results. Try a shorter phrase or command name.';
    for (const match of matches) {
      const link = document.createElement('a');
      link.href = root + match.href;
      for (const [tag, text] of [['small', match.page], ['strong', match.title], ['p', match.text.slice(0, 170)]]) {
        const node = document.createElement(tag);
        node.textContent = text;
        link.append(node);
      }
      results.append(link);
    }
  }
  function openSearch() {
    closeMenu();
    dialog.showModal();
    renderSearch();
    input.focus();
  }
  document.querySelector('.search-trigger').addEventListener('click', openSearch);
  dialog.addEventListener('close', () => document.querySelector('.search-trigger').focus());
  get('search-close').addEventListener('click', () => dialog.close());
  input.addEventListener('input', renderSearch);
  document.addEventListener('keydown', event => {
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
      event.preventDefault();
      if (dialog.open) dialog.close(); else openSearch();
    }
    if (event.key === 'Escape' && menu.getAttribute('aria-expanded') === 'true') {
      closeMenu();
      menu.focus();
    }
  });
  dialog.addEventListener('keydown', event => {
    const links = [...results.querySelectorAll('a')];
    const index = links.indexOf(document.activeElement);
    if (event.key === 'Escape') {
      event.preventDefault();
      dialog.close();
    } else if (event.key === 'ArrowDown') {
      event.preventDefault();
      links[Math.min(index + 1, links.length - 1)]?.focus();
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      if (index <= 0) input.focus(); else links[index - 1].focus();
    } else if (event.key === 'Enter' && document.activeElement === input && links.length) {
      event.preventDefault();
      links[0].click();
    }
  });
  const anchors = [...document.querySelectorAll('.outline a')];
  const progress = get('reading-progress');
  function updateScroll() {
    let active = anchors[0];
    for (const anchor of anchors) {
      if (document.getElementById(anchor.hash.slice(1))?.getBoundingClientRect().top <= 130) active = anchor;
    }
    for (const anchor of anchors) {
      if (anchor === active) anchor.setAttribute('aria-current', 'location');
      else anchor.removeAttribute('aria-current');
    }
    if (progress) {
      const total = document.documentElement.scrollHeight - window.innerHeight;
      progress.style.width = total > 0 ? `${Math.min(100, Math.max(0, (window.scrollY / total) * 100))}%` : '0%';
    }
  }
  window.addEventListener('scroll', updateScroll, { passive: true });
  updateScroll();
})();
