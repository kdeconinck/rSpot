// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
/** Public dashboard data behavior without a browser or external dependencies. */
import assert from "node:assert/strict";
import { test } from "node:test";
import { filterFindings, mergeReports, readSarif, serializeReports, summarize }
  from "../src/machine_output/html/model.mjs";

function result(fields = {}) {
  return { ruleId: "NO_TODO", level: "error", message: { text: "Remove TODO." },
    locations: [{ physicalLocation: { artifactLocation: { uri: "src/a%20%23%C3%A9.txt" },
      region: { startLine: 2, startColumn: 3 } } }], ...fields };
}

function report(results = [result()], tool = "rSpot") {
  return { version: "2.1.0", runs: [{ tool: { driver: { name: tool } }, results }] };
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
  const selected = filterFindings(findings, { query: "A #É", level: "error", tool: "rSpot" });
  // Assert.
  assert.deepEqual(selected, [findings[0]]);
});

test("serialize_reports_hostile_text_escapes_html_and_roundtrips", () => {
  // Arrange.
  const reports = [{ name: "</script>&\u2028\u2029", sarif: report() }];
  // Act.
  const encoded = serializeReports(reports);
  // Assert.
  assert.deepEqual([/[<>&\u2028\u2029]/.test(encoded), JSON.parse(encoded)], [false, reports]);
});
