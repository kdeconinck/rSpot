// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Public editor-model and executable-example behavior without browser dependencies. */
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { highlightSegments, selectionOffsets } from "../editor.mjs";
import { exampleWorkspace } from "../examples.mjs";
import { definitionRequest } from "../workspace.mjs";
import { createEngine } from "../../crates/rspot-wasm/browser.mjs";

test("highlight_segments_unicode_and_incomplete_string_preserve_source", () => {
  // Arrange.
  const text = '// note 😀\nsource txt from "unfinished é';
  // Act.
  const segments = highlightSegments(text);
  // Assert.
  assert.equal(segments.map(segment => segment.text).join(""), text);
});

test("highlight_segments_comment_inside_string_stays_string", () => {
  // Arrange.
  const text = '"// not a comment"';
  // Act.
  const segments = highlightSegments(text);
  // Assert.
  assert.deepEqual(segments[0], { text, kind: "string" });
});

test("highlight_segments_definition_keyword_has_keyword_style", () => {
  // Arrange.
  const text = "forbid";
  // Act.
  const segments = highlightSegments(text);
  // Assert.
  assert.deepEqual(segments[0], { text, kind: "keyword" });
});

test("highlight_segments_define_keyword_has_keyword_style", () => {
  // Arrange.
  const text = "define";
  // Act.
  const segments = highlightSegments(text);
  // Assert.
  assert.deepEqual(segments[0], { text, kind: "keyword" });
});

test("selection_offsets_multibyte_prefix_returns_utf16_selection", () => {
  // Arrange.
  const text = "é 😀 TODO";
  // Act.
  const offsets = selectionOffsets(text, { start: 8, end: 12 });
  // Assert.
  assert.deepEqual(offsets, [5, 9]);
});

const engine = await createEngine(await readFile("target/wasm32-unknown-unknown/release/rspot_wasm.wasm"));

const allExamples = [
  "routes", "modular", "config", "todo",
  "presets", "ignore_strings", "hex_secrets", "timeout_limits", "exclude_generated", "file_sets",
  "nested_calls", "unclosed_files", "highlight_offender", "empty_justifications", "shell_true",
  "method_parameters", "async_without_await", "endpoint_naming", "route_labels", "block_length",
  "comparisons", "booleans", "allowed_regions", "named_expressions",
  "duplicate_rules", "unused_imports", "env_var_reads", "deprecated_helpers", "helpers_in_allow", "declaration_order",
  "audit_annotations", "same_line_order", "rule_exemptions", "package_quotas",
  "pool_weights", "per_file_facts", "require_any",
  "route_to_service", "missing_handlers", "circular_deps", "union_permissions",
  "enrich_endpoints", "expand_placeholders", "resolve_path",
  "inline_suppressions", "rule_tags", "csharp_duplicate_routes", "csharp_opa_routes",
];

for (const name of allExamples) {
  test(`example_workspace_${name}_inline_tests_pass`, () => {
    // Arrange.
    const workspace = exampleWorkspace(name);
    // Act.
    const response = engine.test(definitionRequest(workspace));
    // Assert.
    assert.ok(response.ok && response.result.length > 0 && response.result.every(result => result.passed),
      JSON.stringify(response));
  });

  test(`example_workspace_${name}_analyze_reports_findings`, () => {
    // Arrange.
    const workspace = exampleWorkspace(name);
    // Act.
    const response = engine.analyze(definitionRequest(workspace), workspace.files);
    // Assert.
    assert.ok(response.ok && response.result.length > 0, JSON.stringify(response));
  });
}

test("example_workspace_routes_debug_parse_exposes_captures", () => {
  // Arrange.
  const workspace = exampleWorkspace("routes");
  // Act.
  const response = engine.parse(workspace.definition, workspace.files[0]);
  // Assert.
  assert.deepEqual(Object.keys(response.result[0].data.matches[0].captures).sort(), ["chain", "path", "verb"]);
});
