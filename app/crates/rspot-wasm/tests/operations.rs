// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Public browser operation behavior through the JSON response API.
use rspot_wasm::execute;

const DEFINITION: &str = r#"source txt from "**/*.txt" {
  warn TODO forbid name:"TODO" message "Remove {name}."
}"#;

#[test]
fn execute_invalid_definition_returns_original_span() {
    // Arrange.
    let definition = "@";

    // Act.
    let response = execute("analyze", definition, &[]);

    // Assert.
    assert!(response.contains(r#""span":{"start":0,"end":1}"#));
}

#[test]
fn execute_duplicate_sources_returns_definition_error() {
    // Arrange.
    let definition = format!("{DEFINITION}\n{DEFINITION}");

    // Act.
    let response = execute("analyze", &definition, &[]);

    // Assert.
    assert!(response.contains(r#""kind":"definition","message":"Duplicate source name""#));
}

#[test]
fn execute_import_returns_located_error() {
    // Arrange.
    let definition = "import \"a.rspot\"";

    // Act.
    let response = execute("test", definition, &[]);

    // Assert.
    assert!(response.contains(r#""message":"Browser definitions must be self-contained","span":{"start":7,"end":16}"#));
}

#[test]
fn execute_unknown_operation_returns_request_error() {
    // Arrange.
    let operation = "unknown";

    // Act.
    let response = execute(operation, DEFINITION, &[]);

    // Assert.
    assert_eq!(
        response,
        r#"{"ok":false,"errors":[{"kind":"request","message":"Unknown operation","span":null}]}"#
    );
}

#[test]
fn tokenize_multiple_files_returns_request_error() {
    // Arrange.
    let files = [("a.txt", "TODO"), ("b.txt", "TODO")];

    // Act.
    let response = execute("tokenize", DEFINITION, &files);

    // Assert.
    assert!(response.contains("Debug operations require exactly one file"));
}

#[test]
fn tokenize_excluded_file_returns_request_error() {
    // Arrange.
    let files = [("a.rs", "TODO")];

    // Act.
    let response = execute("tokenize", DEFINITION, &files);

    // Assert.
    assert!(response.contains("No source block matches the file path"));
}

#[test]
fn analyze_duplicate_normalized_paths_returns_request_error() {
    // Arrange.
    let files = [("dir/a.txt", ""), ("dir\\a.txt", "")];

    // Act.
    let response = execute("analyze", DEFINITION, &files);

    // Assert.
    assert!(response.contains("Duplicate file path"));
}

#[test]
fn analyze_no_files_returns_empty_findings() {
    // Arrange.
    let files = [];

    // Act.
    let response = execute("analyze", DEFINITION, &files);

    // Assert.
    assert_eq!(response, r#"{"ok":true,"result":[]}"#);
}

#[test]
fn analyze_reversed_files_preserves_diagnostic_order() {
    // Arrange.
    let files = [("b.txt", "TODO"), ("a.txt", "TODO")];
    let reversed = [files[1], files[0]];

    // Act.
    let response = execute("analyze", DEFINITION, &files);

    // Assert.
    assert_eq!(response, execute("analyze", DEFINITION, &reversed));
}

#[test]
fn plan_and_inspect_all_and_suppressed_return_expected_models() {
    // Arrange.
    let def = r#"
source Graph from "**/*.dep" {
  ignore comments "//"
  fact Edge match from:ident "->" to:ident
  warn NO_TODO forbid "TODO" message "todo" why "Finish work."
}
derive Flow.Cycles from Graph.Edge
  transitive on (to == from) as end
  where from == end.to
"#;
    let files = [("a.dep", "A -> B\nB -> A\nTODO // spot:ignore NO_TODO -- later\n")];

    // Act.
    let plan = execute("plan", def, &[]);
    let inspected = execute("inspectAll", def, &files);
    let suppressed = execute("suppressed", def, &files);

    // Assert.
    assert!(plan.contains(r#""crossPlan":[{"index":0,"kind":"derive""#));
    assert!(plan.contains(r#""name":"Edge","fields":["from","to"]"#));
    assert!(plan.contains(r#""why":"Finish work.""#));
    assert!(plan.contains(r#""on":["to == from"]"#));
    assert!(plan.contains(r#""reason":"Follows linked facts transitively"#));
    assert!(inspected.contains(r#""source":"Flow""#));
    assert!(inspected.contains(r#""depth":2"#));
    assert!(suppressed.contains(r#""reason":"later""#));
}
