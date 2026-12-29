// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Editor split resizing and lightweight workbench controls independent of analysis state. */

/** Enables pointer and keyboard resizing, accessible dialogs, and the results focus mode. */
export function wireLayout() {
  const split = document.getElementById("editor-divider");
  const editors = document.getElementById("workbench");
  function resize(value) {
    value = Math.min(75, Math.max(25, value));
    editors.style.setProperty("--editor-split", `${value}%`);
    split.setAttribute("aria-valuenow", String(Math.round(value)));
  }
  split.addEventListener("pointerdown", event => {
    event.preventDefault();
    split.setPointerCapture(event.pointerId);
  });
  split.addEventListener("pointermove", event => {
    if (!split.hasPointerCapture(event.pointerId)) return;
    const bounds = editors.getBoundingClientRect();
    resize((event.clientX - bounds.left) / bounds.width * 100);
  });
  split.addEventListener("pointerup", event => split.releasePointerCapture(event.pointerId));
  split.addEventListener("keydown", event => {
    const value = Number(split.getAttribute("aria-valuenow"));
    const next = { ArrowLeft: value - 5, ArrowRight: value + 5, Home: 25, End: 75 }[event.key];
    if (next === undefined) return;
    event.preventDefault();
    resize(next);
  });
  document.getElementById("help").addEventListener("click", () => document.getElementById("guide").showModal());
  document.getElementById("close-guide").addEventListener("click", () => document.getElementById("guide").close());
  const expand = document.getElementById("expand-results");
  expand.addEventListener("click", () => {
    const expanded = document.body.classList.toggle("results-expanded");
    expand.setAttribute("aria-pressed", String(expanded));
    expand.setAttribute("aria-label", expanded ? "Restore editors" : "Expand results");
    expand.title = expanded ? "Restore editors" : "Expand results";
  });
  const theme = document.getElementById("theme");
  theme.addEventListener("click", () => {
    const dark = document.body.dataset.theme !== "dark";
    document.body.dataset.theme = dark ? "dark" : "light";
    document.body.style.colorScheme = dark ? "dark" : "light";
    theme.setAttribute("aria-pressed", String(dark));
    theme.setAttribute("aria-label", dark ? "Switch to light theme" : "Switch to dark theme");
    theme.title = dark ? "Switch to light theme" : "Switch to dark theme";
  });
  const tabs = document.getElementById("editor-tabs");
  tabs.addEventListener("wheel", event => {
    if (!event.deltaY || event.deltaX || tabs.scrollWidth <= tabs.clientWidth) return;
    event.preventDefault();
    tabs.scrollLeft += event.deltaY;
  }, { passive: false });
}
