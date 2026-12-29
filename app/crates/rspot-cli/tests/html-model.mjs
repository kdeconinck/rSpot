// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Public dashboard data behavior without a browser or external dependencies. */
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  facetCounts, filterFindings, groupFindings, mergeReports, readSarif, scopedPlaygroundBundle, serializeReports,
  summarize,
} from "../src/machine_output/html/model.mjs";
import { snippetLines } from "../src/machine_output/html/snippets.mjs";
import { buildPlaygroundZip } from "../src/machine_output/html/zip.mjs";
import { importWorkspace } from "../../../playground/archive.mjs";

function result(fields = {}) {
  return { ruleId: "NO_TODO", level: "error", message: { text: "Remove TODO." },
    locations: [{ physicalLocation: { artifactLocation: { uri: "src/a%20%23%C3%A9.txt" },
      region: { startLine: 2, startColumn: 3 } } }], ...fields };
}

function report(results = [result()], tool = "rSpot") {
  return { version: "2.1.0", runs: [{ tool: { driver: { name: tool } }, results }] };
}

function snippetLocation(physical, columnKind) {
  const sarif = report([result({ locations: [{ physicalLocation: physical }] })]);
  sarif.runs[0].columnKind = columnKind;
  return readSarif(sarif, "snippets.sarif")[0].locations[0];
}

test("read_sarif_multiple_runs_retains_tool_identity", () => {
  // Arrange.
  const sarif = report();
  sarif.runs.push(...report([result()], "Another tool").runs);
  // Act.
  const findings = readSarif(sarif, "import.sarif");
  // Assert.
  assert.deepEqual(findings.map(item => item.tool), ["rSpot", "Another tool"]);
});

test("read_sarif_encoded_location_decodes_path_and_positions", () => {
  // Arrange.
  const sarif = report();
  // Act.
  const [finding] = readSarif(sarif, "import.sarif");
  // Assert.
  assert.deepEqual(finding.locations, [{ path: "src/a #é.txt", line: 2, column: 3,
    endLine: null, endColumn: null }]);
});

test("read_sarif_rule_index_resolves_rule_id_and_default_severity", () => {
  // Arrange.
  const sarif = report([result({ ruleId: undefined, ruleIndex: 0, level: undefined })]);
  sarif.runs[0].tool.driver.rules = [{ id: "RULE", defaultConfiguration: { level: "note" } }];
  // Act.
  const [finding] = readSarif(sarif, "import.sarif");
  // Assert.
  assert.deepEqual([finding.rule, finding.level], ["RULE", "note"]);
});

test("read_sarif_rule_tags_reads_driver_rule_properties", () => {
  // Arrange.
  const sarif = report([result({ ruleId: "NO_EVAL" })]);
  sarif.runs[0].tool.driver.rules = [{ id: "NO_EVAL", properties: { tags: ["security", "ci"] } }];
  // Act.
  const [finding] = readSarif(sarif, "import.sarif");
  // Assert.
  assert.deepEqual(finding.tags, ["security", "ci"]);
});

test("read_sarif_result_tags_merges_and_deduplicates_non_empty_strings", () => {
  // Arrange.
  const sarif = report([result({ ruleId: "NO_EVAL", properties: { tags: ["ci", " ", 42, "audit"] } })]);
  sarif.runs[0].tool.driver.rules = [{ id: "NO_EVAL", properties: { tags: ["security", "ci"] } }];
  // Act.
  const [finding] = readSarif(sarif, "import.sarif");
  // Assert.
  assert.deepEqual(finding.tags, ["security", "ci", "audit"]);
});

test("read_sarif_artifact_index_resolves_base_uri", () => {
  // Arrange.
  const sarif = report([result({ locations: [{ physicalLocation: { artifactLocation: { index: 0 } } }] })]);
  sarif.runs[0].artifacts = [{ location: { uri: "src/a.txt", uriBaseId: "ROOT" } }];
  sarif.runs[0].originalUriBaseIds = { ROOT: { uri: "file:///repo/" } };
  // Act.
  const [finding] = readSarif(sarif, "import.sarif");
  // Assert.
  assert.equal(finding.locations[0].path, "file:///repo/src/a.txt");
});

test("read_sarif_missing_location_retains_project_finding", () => {
  // Arrange.
  const sarif = report([result({ locations: undefined, level: undefined })]);
  // Act.
  const [finding] = readSarif(sarif, "import.sarif");
  // Assert.
  assert.deepEqual([finding.locations, finding.level], [[], "warning"]);
});

test("read_sarif_message_identifier_resolves_plain_text_template", () => {
  // Arrange.
  const sarif = report([result({ message: { id: "remove", arguments: ["TODO"] } })]);
  sarif.runs[0].tool.driver.globalMessageStrings = { remove: { text: "Remove {0}." } };
  // Act.
  const [finding] = readSarif(sarif, "import.sarif");
  // Assert.
  assert.equal(finding.message, "Remove TODO.");
});

test("read_sarif_markdown_message_preserves_literal_markup", () => {
  // Arrange.
  const sarif = report([result({ message: { markdown: "<img src=x onerror=alert(1)>" } })]);
  // Act.
  const [finding] = readSarif(sarif, "import.sarif");
  // Assert.
  assert.equal(finding.message, "<img src=x onerror=alert(1)>");
});

test("read_sarif_empty_runs_returns_no_findings", () => {
  // Arrange.
  const sarif = { version: "2.1.0", runs: [] };
  // Act.
  const findings = readSarif(sarif, "empty.sarif");
  // Assert.
  assert.deepEqual(findings, []);
});

test("read_sarif_source_snippets_prefers_surrounding_context", () => {
  // Arrange.
  const physical = { region: { startLine: 2, startColumn: 3, snippet: { text: "TODO" } },
    contextRegion: { startLine: 1, snippet: { text: "header\n  TODO\nfooter" } } };
  // Act.
  const location = snippetLocation(physical, "unicodeCodePoints");
  // Assert.
  assert.deepEqual(location.snippet, { text: "header\n  TODO\nfooter", line: 1, column: 1,
    exact: false, columnKind: "unicodeCodePoints" });
});

test("read_sarif_invalid_context_snippet_falls_back_to_exact_region", () => {
  // Arrange.
  const physical = { region: { startLine: 2, snippet: { text: "TODO" } }, contextRegion: { snippet: { text: 42 } } };
  // Act.
  const location = snippetLocation(physical);
  // Assert.
  assert.deepEqual(location.snippet, { text: "TODO", line: 2, column: 1, exact: true, columnKind: "utf16CodeUnits" });
});

for (const [scenario, sarif] of [
  ["wrong_version", { version: "1.0", runs: [] }],
  ["invalid_run", { version: "2.1.0", runs: [null] }],
  ["missing_tool", { version: "2.1.0", runs: [{ results: [] }] }],
  ["invalid_results", { version: "2.1.0", runs: [{ tool: { driver: { name: "rSpot" } }, results: {} }] }],
  ["missing_message", report([result({ message: null })])],
  ["invalid_level", report([result({ level: "urgent" })])],
  ["invalid_locations", report([result({ locations: {} })])],
]) {
  test(`read_sarif_${scenario}_rejects_import`, () => {
    // Arrange / Act / Assert.
    assert.throws(() => readSarif(sarif, "invalid.sarif"));
  });
}

test("merge_reports_duplicate_results_retains_both_report_names", () => {
  // Arrange.
  const reports = [{ name: "one.sarif", sarif: report() }, { name: "two.sarif", sarif: report() }];
  // Act.
  const findings = mergeReports(reports);
  // Assert.
  assert.deepEqual(findings.map(item => item.reports), [["one.sarif", "two.sarif"]]);
});

test("merge_reports_different_tools_preserves_distinct_findings", () => {
  // Arrange.
  const reports = [{ name: "one", sarif: report() }, { name: "two", sarif: report([result()], "Other") }];
  // Act.
  const findings = mergeReports(reports);
  // Assert.
  assert.equal(findings.length, 2);
});

test("merge_reports_different_regions_preserves_distinct_findings", () => {
  // Arrange.
  const second = result();
  second.locations[0].physicalLocation.region.startLine = 3;
  // Act.
  const findings = mergeReports([{ name: "one", sarif: report([result(), second]) }]);
  // Assert.
  assert.equal(findings.length, 2);
});

for (const [scenario, sourceFirst] of [["source_first", true], ["source_last", false]]) {
  test(`merge_reports_${scenario}_enriches_duplicate_without_adding_finding`, () => {
    // Arrange.
    const plain = { name: "plain", sarif: report() };
    const enriched = { name: "source", sarif: report() };
    const context = "header\n  TODO\nfooter";
    enriched.sarif.runs[0].results[0].locations[0].physicalLocation.contextRegion =
      { startLine: 1, snippet: { text: context } };
    // Act.
    const findings = mergeReports(sourceFirst ? [enriched, plain] : [plain, enriched]);
    // Assert.
    assert.deepEqual(findings.map(item => item.locations[0].snippet.text), [context]);
  });
}

test("merge_reports_duplicate_result_merges_tags_without_adding_finding", () => {
  // Arrange.
  const plain = { name: "plain", sarif: report() };
  const tagged = { name: "tagged", sarif: report() };
  tagged.sarif.runs[0].tool.driver.rules = [{ id: "NO_TODO", properties: { tags: ["security", "ci"] } }];
  // Act.
  const findings = mergeReports([plain, tagged]);
  // Assert.
  assert.deepEqual([findings.length, findings[0].tags], [1, ["security", "ci"]]);
});

test("summarize_mixed_severities_counts_unique_paths", () => {
  // Arrange.
  const findings = readSarif(report([result(), result({ level: "warning" }), result({ level: "none" })]), "one");
  // Act.
  const totals = summarize(findings);
  // Assert.
  assert.deepEqual(totals, { errors: 1, warnings: 1, notes: 1, files: 1 });
});

test("filter_findings_combined_filters_matches_literal_text", () => {
  // Arrange.
  const findings = readSarif(report([result(), result({ level: "note" })]), "one");
  // Act.
  const selected = filterFindings(findings, { query: "A #É", levels: ["error"], tools: ["rSpot"] });
  // Assert.
  assert.deepEqual(selected, [findings[0]]);
});

test("filter_findings_multiple_levels_tools_and_tags_matches_union_within_facets", () => {
  // Arrange.
  const rspot = report([
    result({ ruleId: "SEC_ERR", level: "error" }),
    result({ ruleId: "STYLE_WARN", level: "warning" }),
    result({ ruleId: "INFO_NOTE", level: "note" }),
  ]);
  rspot.runs[0].tool.driver.rules = [
    { id: "SEC_ERR", properties: { tags: ["security"] } },
    { id: "STYLE_WARN", properties: { tags: ["style"] } },
    { id: "INFO_NOTE", properties: { tags: ["ci"] } },
  ];
  const other = report([result({ ruleId: "OTHER_ERR", level: "error" })], "Other");
  other.runs[0].tool.driver.rules = [{ id: "OTHER_ERR", properties: { tags: ["security"] } }];
  const findings = [...readSarif(rspot, "one"), ...readSarif(other, "two")];
  // Act.
  const selected = filterFindings(findings, {
    levels: ["error", "warning"],
    tools: ["rSpot", "Other"],
    tags: ["security", "style"],
  });
  // Assert.
  assert.deepEqual(selected.map(item => item.rule), ["SEC_ERR", "STYLE_WARN", "OTHER_ERR"]);
});

test("filter_findings_tag_filter_matches_selected_tag", () => {
  // Arrange.
  const sarif = report([
    result({ ruleId: "SEC" }),
    result({ ruleId: "STYLE" }),
  ]);
  sarif.runs[0].tool.driver.rules = [
    { id: "SEC", properties: { tags: ["security"] } },
    { id: "STYLE", properties: { tags: ["style"] } },
  ];
  const findings = readSarif(sarif, "one");
  // Act.
  const selected = filterFindings(findings, { tags: ["security"] });
  // Assert.
  assert.deepEqual(selected.map(item => item.rule), ["SEC"]);
});

test("facet_counts_mixed_findings_returns_sorted_counts_per_facet", () => {
  // Arrange.
  const sarif = report([
    result({ ruleId: "A", level: "error" }),
    result({ ruleId: "B", level: "warning" }),
  ]);
  sarif.runs[0].tool.driver.rules = [
    { id: "A", properties: { tags: ["security", "ci"] } },
    { id: "B", properties: { tags: ["ci"] } },
  ];
  const findings = readSarif(sarif, "one");
  // Act.
  const facets = facetCounts(findings);
  // Assert.
  assert.deepEqual(facets, {
    levels: [
      { value: "error", label: "Errors", count: 1 },
      { value: "warning", label: "Warnings", count: 1 },
      { value: "note", label: "Notes", count: 0 },
    ],
    tools: [{ value: "rSpot", count: 2 }],
    tags: [{ value: "ci", count: 2 }, { value: "security", count: 1 }],
  });
});

test("filter_findings_query_matches_tag_text", () => {
  // Arrange.
  const sarif = report([result({ ruleId: "SEC" }), result({ ruleId: "STYLE" })]);
  sarif.runs[0].tool.driver.rules = [
    { id: "SEC", properties: { tags: ["security"] } },
    { id: "STYLE", properties: { tags: ["style"] } },
  ];
  const findings = readSarif(sarif, "one");
  // Act.
  const selected = filterFindings(findings, { query: "SECUR" });
  // Assert.
  assert.deepEqual(selected.map(item => item.rule), ["SEC"]);
});

test("group_findings_no_grouping_retains_finding_order", () => {
  // Arrange.
  const findings = readSarif(report([result(), result({ ruleId: "OTHER" })]), "one");
  // Act.
  const groups = groupFindings(findings);
  // Assert.
  assert.deepEqual(groups, [{ label: "", findings }]);
});

test("group_findings_diagnostic_combines_same_rule_across_severities", () => {
  // Arrange.
  const findings = readSarif(report([result(), result({ level: "warning" })]), "one");
  // Act.
  const groups = groupFindings(findings, "diagnostic");
  // Assert.
  assert.deepEqual(groups, [{ label: "NO_TODO · rSpot", findings }]);
});

test("group_findings_diagnostic_keeps_tools_separate", () => {
  // Arrange.
  const findings = [...readSarif(report(), "one"), ...readSarif(report([result()], "Another tool"), "two")];
  // Act.
  const groups = groupFindings(findings, "diagnostic");
  // Assert.
  assert.deepEqual(groups.map(group => [group.label, group.findings.length]),
    [["NO_TODO · Another tool", 1], ["NO_TODO · rSpot", 1]]);
});

test("group_findings_file_combines_different_rules_in_same_file", () => {
  // Arrange.
  const findings = readSarif(report([result(), result({ ruleId: "OTHER" })]), "one");
  // Act.
  const groups = groupFindings(findings, "file");
  // Assert.
  assert.deepEqual(groups, [{ label: "src/a #é.txt", findings }]);
});

test("group_findings_file_uses_primary_location_only", () => {
  // Arrange.
  const item = result();
  item.locations.push({ physicalLocation: { artifactLocation: { uri: "another.txt" } } });
  const findings = readSarif(report([item]), "one");
  // Act.
  const groups = groupFindings(findings, "file");
  // Assert.
  assert.deepEqual(groups, [{ label: "src/a #é.txt", findings }]);
});

test("group_findings_file_retains_rspot_results_without_locations_under_repository", () => {
  // Arrange.
  const findings = readSarif(report([result({ locations: [] })]), "one");
  // Act.
  const groups = groupFindings(findings, "file");
  // Assert.
  assert.deepEqual(groups, [{ label: "Repository", findings }]);
});

test("group_findings_file_retains_external_results_without_locations", () => {
  // Arrange.
  const findings = readSarif(report([result({ locations: [] })], "Other scanner"), "one");
  // Act.
  const groups = groupFindings(findings, "file");
  // Assert.
  assert.deepEqual(groups, [{ label: "No physical location", findings }]);
});

test("group_findings_empty_collection_returns_no_groups", () => {
  // Arrange / Act.
  const groups = groupFindings([], "file");
  // Assert.
  assert.deepEqual(groups, []);
});

for (const [kind, startColumn] of [["unicodeCodePoints", 3], ["utf16CodeUnits", 4]]) {
  const scenario = kind === "unicodeCodePoints" ? "unicode_code_points" : "utf16_code_units";
  test(`snippet_lines_${scenario}_highlights_after_astral_character`, () => {
    // Arrange.
    const location = snippetLocation({ region: { startLine: 7, startColumn, endColumn: startColumn + 4 },
      contextRegion: { startLine: 7, snippet: { text: "😀 TODO!" } } }, kind);
    // Act.
    const lines = snippetLines(location);
    // Assert.
    assert.deepEqual(lines, [{ number: 7, before: "😀 ", highlight: "TODO", after: "!", insertion: false }]);
  });
}

test("snippet_lines_multiline_match_numbers_and_highlights_crlf_source", () => {
  // Arrange.
  const location = snippetLocation({ region: { startLine: 2, startColumn: 1, endLine: 3, endColumn: 6 },
    contextRegion: { startLine: 1, snippet: { text: "before\r\nTODO\r\nFIXME\r\nafter\r\n" } } });
  // Act.
  const lines = snippetLines(location);
  // Assert.
  assert.deepEqual(lines.map(line => [line.number, line.highlight]), [[1, ""], [2, "TODO"], [3, "FIXME"], [4, ""]]);
});

test("snippet_lines_exclusive_next_line_end_leaves_following_line_unmarked", () => {
  // Arrange.
  const location = snippetLocation({ region: { startLine: 2, startColumn: 1, endLine: 3, endColumn: 1 },
    contextRegion: { startLine: 1, snippet: { text: "before\nTODO\nFIXME" } } });
  // Act.
  const lines = snippetLines(location);
  // Assert.
  assert.deepEqual(lines.map(line => line.highlight), ["", "TODO", ""]);
});

test("snippet_lines_partial_context_accounts_for_start_column", () => {
  // Arrange.
  const location = snippetLocation({ region: { startLine: 10, startColumn: 12, endColumn: 16 },
    contextRegion: { startLine: 10, startColumn: 5, snippet: { text: "prefix TODO after" } } });
  // Act.
  const lines = snippetLines(location);
  // Assert.
  assert.deepEqual(lines, [{ number: 10, before: "prefix ", highlight: "TODO", after: " after", insertion: false }]);
});

test("snippet_lines_exact_region_marks_fragment_without_padding", () => {
  // Arrange.
  const location = snippetLocation({ region: { startLine: 8, startColumn: 7, snippet: { text: "TODO" } } });
  // Act.
  const lines = snippetLines(location);
  // Assert.
  assert.deepEqual(lines, [{ number: 8, before: "", highlight: "TODO", after: "", insertion: false }]);
});

test("snippet_lines_empty_match_marks_insertion_position", () => {
  // Arrange.
  const location = snippetLocation({ region: { startLine: 1, startColumn: 2, endColumn: 2 },
    contextRegion: { startLine: 1, snippet: { text: "abc" } } });
  // Act.
  const lines = snippetLines(location);
  // Assert.
  assert.deepEqual(lines, [{ number: 1, before: "a", highlight: "", after: "bc", insertion: true }]);
});

test("snippet_lines_missing_source_returns_no_preview", () => {
  // Arrange.
  const [finding] = readSarif(report(), "plain.sarif");
  // Act.
  const lines = snippetLines(finding.locations[0]);
  // Assert.
  assert.deepEqual(lines, []);
});

test("serialize_reports_hostile_text_escapes_html_and_roundtrips", () => {
  // Arrange.
  const reports = [{ name: "</script>&\u2028\u2029", sarif: report() }];
  // Act.
  const encoded = serializeReports(reports);
  // Assert.
  assert.deepEqual([/[<>&\u2028\u2029]/.test(encoded), JSON.parse(encoded)], [false, reports]);
});

test("build_playground_zip_roundtrips_through_playground_importer", async () => {
  // Arrange.
  const blobs = [
    'import "helpers.rspot"\nsource js from "*.js" { error NO_EVAL forbid "eval" message "m" }',
    'define helper(x) = x == "eval"',
    "eval(userInput);",
  ];
  const bundle = {
    definitions: [
      { path: "rules.rspot", id: 0 },
      { path: "helpers.rspot", id: 1 },
    ],
    files: [{ path: "src/app.js", id: 2 }],
    omitted: 0,
  };
  // Act.
  const bytes = buildPlaygroundZip(bundle, blobs);
  const workspace = await importWorkspace(bytes);
  // Assert.
  assert.deepEqual(workspace, {
    definition: blobs[0],
    definitions: [{ path: "helpers.rspot", text: blobs[1] }],
    files: [{ path: "src/app.js", text: blobs[2] }],
  });
});

test("scoped_playground_bundle_single_file_rule_keeps_only_finding_file", () => {
  // Arrange.
  const rules = {
    NO_TODO: {
      definitions: [{ path: "rules.rspot", id: 0 }],
      files: [{ path: "a.txt", id: 1 }, { path: "b.txt", id: 2 }],
      crossFile: false,
      omitted: 2,
    },
  };
  const item = { tool: "rSpot", rule: "NO_TODO", locations: [{ path: "b.txt" }] };
  // Act.
  const scoped = scopedPlaygroundBundle(rules, item);
  // Assert.
  assert.deepEqual([scoped.files, scoped.omitted], [[{ path: "b.txt", id: 2 }], 0]);
});

test("scoped_playground_bundle_cross_file_rule_moves_finding_file_first", () => {
  // Arrange.
  const rules = {
    DUP: {
      definitions: [{ path: "rules.rspot", id: 0 }],
      files: [{ path: "a.txt", id: 1 }, { path: "b.txt", id: 2 }],
      crossFile: true,
      omitted: 0,
    },
  };
  const item = { tool: "rSpot", rule: "DUP", locations: [{ path: "b.txt" }] };
  // Act.
  const scoped = scopedPlaygroundBundle(rules, item);
  // Assert.
  assert.deepEqual(scoped.files.map(file => file.path), ["b.txt", "a.txt"]);
});
