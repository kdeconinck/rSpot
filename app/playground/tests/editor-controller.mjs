// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Scroll and last-line behavior through the editor controller and its public native-input events. */
import assert from "node:assert/strict";
import { test } from "node:test";
import { createEditor } from "../editor.mjs";

class EditorNode {
  constructor(text = "") {
    this.text = text;
    this.children = [];
    this.style = {};
    this.value = "";
    this.selectionStart = 0;
    this.scrollTop = 0;
    this.scrollLeft = 0;
    this.clientWidth = 300;
    this.clientHeight = 180;
    this.listeners = new Map();
  }
  get textContent() { return this.text + this.children.map(node => node.textContent).join(""); }
  set textContent(text) { this.text = text; this.children = []; }
  append(node) { this.children.push(node); }
  replaceChildren() { this.text = ""; this.children = []; }
  setSelectionRange(start) { this.selectionStart = start; }
  addEventListener(event, callback) { this.listeners.set(event, callback); }
  scroll() { this.listeners.get("scroll")(); }
}

function editorFixture() {
  const nodes = new Map();
  globalThis.document = {
    getElementById(id) {
      if (!nodes.has(id)) nodes.set(id, new EditorNode());
      return nodes.get(id);
    },
    createElement() { return new EditorNode(); },
    createTextNode(text) { return new EditorNode(text); },
  };
  const editor = createEditor("source", () => {});
  return { editor, input: nodes.get("source"), paint: nodes.get("source-highlight"),
    viewport: nodes.get("source-viewport"), lines: nodes.get("source-lines") };
}

test("scroll_native_input_moves_paint_and_gutter_by_identical_offset", () => {
  // Arrange.
  const { editor, input, paint, lines } = editorFixture();
  editor.set("a\nb\nc\nd");
  input.scrollTop = 27.5;
  input.scrollLeft = 48;
  // Act.
  input.scroll();
  // Assert.
  assert.deepEqual([paint.style.transform, lines.style.transform],
    ["translate(-48px, -27.5px)", "translateY(-27.5px)"]);
});

test("scroll_native_input_clips_paint_to_viewport_excluding_scrollbars", () => {
  // Arrange.
  const { input, viewport } = editorFixture();
  input.clientWidth = 284;
  input.clientHeight = 164;
  // Act.
  input.scroll();
  // Assert.
  assert.deepEqual([viewport.style.width, viewport.style.height], ["284px", "164px"]);
});

test("set_trailing_newline_preserves_final_editable_row", () => {
  // Arrange.
  const { editor, paint, lines } = editorFixture();
  // Act.
  editor.set("a\n");
  // Assert.
  assert.deepEqual([paint.textContent, lines.children.length], ["a\n\u200b", 2]);
});

test("set_text_without_trailing_newline_does_not_add_phantom_row", () => {
  // Arrange.
  const { editor, paint, lines } = editorFixture();
  // Act.
  editor.set("a");
  // Assert.
  assert.deepEqual([paint.textContent, lines.children.length], ["a\u200b", 1]);
});

test("scroll_bottom_offset_never_clamps_against_paint_scroll_range", () => {
  // Arrange.
  const { editor, input, paint } = editorFixture();
  editor.set("a\nb");
  Object.defineProperty(paint, "scrollTop", { set() { throw new Error("Paint must not own a scroll range"); } });
  input.scrollTop = 2000;
  // Act.
  input.scroll();
  // Assert.
  assert.equal(paint.style.transform, "translate(0px, -2000px)");
});
