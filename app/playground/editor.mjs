// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Accessible native text editing with a synchronized syntax layer, gutter, and byte-span navigation. */
const keywords = new Set(("import define source from excluding preset ignore comments strings except fact match warn "
  + "error info forbid require unique matching on by for each in where message why fix delete with tags report unless "
  + "within before after same line adjacent to group derive join left as transitive max depth followed preceded test "
  + "expect none at token pattern ident int str doc_comment newline parens braces brackets contains does not contain "
  + "exists count lookup resolve format all any item item_count true false").split(" "));
const syntax = /\/\/[^\n]*|#[^\n]*|"""[^]*?"""|"(?:\\[^]|[^"\\])*"|'(?:\\.|[^'\\])*'|\d+\b|\b\w+\b|[{}():.=|!*+<>-]/gu;

/** Returns text-preserving highlight segments, including incomplete strings during editing. */
export function highlightSegments(text) {
  const segments = [];
  let end = 0;
  for (const match of text.matchAll(syntax)) {
    if (match.index > end) segments.push({ text: text.slice(end, match.index), kind: "" });
    const word = match[0];
    let kind = "";
    if (word.startsWith("//") || word.startsWith("#")) kind = "comment";
    else if (word.startsWith('"') || word.startsWith("'")) kind = "string";
    else if (keywords.has(word)) kind = "keyword";
    else if (/^\d/u.test(word)) kind = "number";
    else if (/^[^\w]/u.test(word)) kind = "operator";
    segments.push({ text: word, kind });
    end = match.index + word.length;
  }
  segments.push({ text: text.slice(end), kind: "" });
  return segments;
}

/** Converts the engine's UTF-8 byte span into textarea UTF-16 selection offsets. */
export function selectionOffsets(text, span) {
  const bytes = new TextEncoder().encode(text);
  const decoder = new TextDecoder();
  return [span.start, span.end].map(offset => decoder.decode(bytes.subarray(0, offset)).length);
}

/** Creates an editor controller around the existing semantic textarea and decorative layers. */
export function createEditor(id, changed) {
  const input = document.getElementById(id);
  const highlight = document.getElementById(`${id}-highlight`);
  const viewport = document.getElementById(`${id}-viewport`);
  const lines = document.getElementById(`${id}-lines`);
  const cursor = document.getElementById(`${id}-cursor`);
  let marked = null;

  function updateCursor() {
    const before = input.value.slice(0, input.selectionStart);
    const row = before.split("\n").length;
    const column = [...before.slice(before.lastIndexOf("\n") + 1)].length + 1;
    cursor.textContent = `Ln ${row}, Col ${column}`;
  }

  function syncScroll() {
    // The textarea owns scrolling; the paint layer never clamps offsets in a second scroll container.
    highlight.style.transform = `translate(${-input.scrollLeft}px, ${-input.scrollTop}px)`;
    if (input.clientWidth > 0) {
      viewport.style.width = `${input.clientWidth}px`;
      viewport.style.height = `${input.clientHeight}px`;
    }
    lines.style.transform = `translateY(${-input.scrollTop}px)`;
  }

  function refresh() {
    highlight.replaceChildren();
    for (const segment of highlightSegments(input.value)) {
      const node = document.createElement("span");
      node.textContent = segment.text;
      if (segment.kind) node.className = `syntax-${segment.kind}`;
      highlight.append(node);
    }
    highlight.append(document.createTextNode("\u200b"));
    lines.replaceChildren();
    input.value.split("\n").forEach((_, index) => {
      const line = document.createElement("div");
      line.textContent = String(index + 1);
      if (index + 1 === marked) line.className = "marked";
      lines.append(line);
    });
    syncScroll();
    updateCursor();
  }

  input.addEventListener("input", () => { marked = null; refresh(); changed(input.value); });
  input.addEventListener("scroll", syncScroll);
  if (typeof ResizeObserver !== "undefined") new ResizeObserver(syncScroll).observe(input);
  document.fonts?.ready.then(syncScroll);
  globalThis.addEventListener?.("resize", syncScroll);
  for (const event of ["click", "keyup", "select"]) input.addEventListener(event, updateCursor);
  input.addEventListener("keydown", event => {
    if (event.key === "Escape") { input.blur(); return; }
    if (event.key !== "Tab") return;
    event.preventDefault();
    const start = input.selectionStart;
    const end = input.selectionEnd;
    const lineStart = input.value.lastIndexOf("\n", Math.max(0, start - 1)) + 1;
    if (event.shiftKey || input.value.slice(start, end).includes("\n")) {
      const block = input.value.slice(lineStart, end);
      const replacement = block.split("\n").map(line => event.shiftKey ? line.replace(/^ {1,2}|^\t/u, "")
        : `  ${line}`).join("\n");
      input.setRangeText(replacement, lineStart, end, "select");
    } else input.setRangeText("  ", start, end, "end");
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });

  return {
    set(text) {
      input.value = text;
      input.setSelectionRange(0, 0);
      marked = null;
      input.scrollTop = 0;
      input.scrollLeft = 0;
      refresh();
    },
    focus() { input.focus(); },
    jump(span) {
      const [start, end] = selectionOffsets(input.value, span);
      marked = input.value.slice(0, start).split("\n").length;
      input.focus();
      input.setSelectionRange(start, end);
      const lineHeight = parseFloat(getComputedStyle(input).lineHeight);
      input.scrollTop = Math.max(0, (marked - 4) * lineHeight);
      input.scrollLeft = 0;
      refresh();
    },
  };
}
