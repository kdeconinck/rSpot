// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Virtual definition projects through the public browser-engine API.
use rspot_wasm::{DefinitionProject, execute_project};

const RULES: &str = r#"source txt from "*.txt" { warn A forbid "a" message "found" }"#;

fn analyze(definitions: &[(&str, &str)]) -> String {
    let project = DefinitionProject {
        entry: "rules.rspot",
        files: definitions,
    };

    execute_project("analyze", &project, &[("a.txt", "a")])
}

#[test]
fn analyze_imported_rule_evaluates_source() {
    // Arrange.
    let definitions = [("rules.rspot", r#"import "checks.rspot""#), ("checks.rspot", RULES)];

    // Act.
    let response = analyze(&definitions);

    // Assert.
    assert!(response.contains(r#""ruleId":"A""#));
}

#[test]
fn analyze_nested_relative_import_resolves_parent_directory() {
    // Arrange.
    let definitions = [
        ("rules.rspot", r#"import "rules/one.rspot""#),
        ("rules/one.rspot", r#"import "../shared/two.rspot""#),
        ("shared/two.rspot", RULES),
    ];

    // Act.
    let response = analyze(&definitions);

    // Assert.
    assert!(response.contains(r#""ruleId":"A""#));
}

#[test]
fn analyze_shared_import_loads_definition_once() {
    // Arrange.
    let definitions = [
        ("rules.rspot", "import \"a.rspot\"\nimport \"b.rspot\""),
        ("a.rspot", r#"import "shared.rspot""#),
        ("b.rspot", r#"import "shared.rspot""#),
        ("shared.rspot", RULES),
    ];

    // Act.
    let response = analyze(&definitions);

    // Assert.
    assert_eq!(response.matches(r#""ruleId":"A""#).count(), 1);
}

#[test]
fn analyze_unreferenced_definition_does_not_evaluate_it() {
    // Arrange.
    let definitions = [("rules.rspot", RULES), ("unused.rspot", "@")];

    // Act.
    let response = analyze(&definitions);

    // Assert.
    assert!(response.contains(r#""ruleId":"A""#));
}

#[test]
fn analyze_missing_import_returns_importer_path_and_span() {
    // Arrange.
    let definitions = [("rules.rspot", r#"import "missing.rspot""#)];

    // Act.
    let response = analyze(&definitions);

    // Assert.
    assert!(response.contains(concat!(
        r#""path":"rules.rspot","message":"Cannot read definition 'missing.rspot'","#,
        r#""span":{"start":7,"end":22}"#,
    )));
}

#[test]
fn analyze_import_cycle_returns_closing_import_location() {
    // Arrange.
    let definitions = [
        ("rules.rspot", r#"import "a.rspot""#),
        ("a.rspot", r#"import "rules.rspot""#),
    ];

    // Act.
    let response = analyze(&definitions);

    // Assert.
    assert!(response.contains(concat!(
        r#""path":"a.rspot","message":"Import cycle: rules.rspot -> a.rspot -> rules.rspot","#,
        r#""span":{"start":7,"end":20}"#,
    )));
}

#[test]
fn analyze_invalid_imported_definition_retains_local_span() {
    // Arrange.
    let definitions = [("rules.rspot", r#"import "bad.rspot""#), ("bad.rspot", "@")];

    // Act.
    let response = analyze(&definitions);

    // Assert.
    assert!(response.contains(r#""path":"bad.rspot""#) && response.contains(r#""span":{"start":0,"end":1}"#));
}

#[test]
fn analyze_duplicate_source_names_locates_later_definition() {
    // Arrange.
    let definitions = [
        ("rules.rspot", "import \"a.rspot\"\nimport \"b.rspot\""),
        ("a.rspot", RULES),
        ("b.rspot", RULES),
    ];

    // Act.
    let response = analyze(&definitions);

    // Assert.
    assert!(response.contains(r#""path":"b.rspot","message":"Duplicate source name""#));
}

#[test]
fn analyze_normalized_duplicate_paths_rejects_ambiguous_workspace() {
    // Arrange.
    let definitions = [("rules.rspot", RULES), ("folder/../rules.rspot", RULES)];

    // Act.
    let response = analyze(&definitions);

    // Assert.
    assert!(response.contains("Duplicate definition path"));
}

#[test]
fn analyze_import_outside_workspace_rejects_parent_escape() {
    // Arrange.
    let definitions = [("rules.rspot", r#"import "../outside.rspot""#)];

    // Act.
    let response = analyze(&definitions);

    // Assert.
    assert!(response.contains(r#""path":"rules.rspot","message":"Invalid definition path""#));
}

#[test]
fn analyze_nested_absolute_import_rejects_absolute_path() {
    // Arrange.
    let definitions = [
        ("rules.rspot", r#"import "rules/a.rspot""#),
        ("rules/a.rspot", r#"import "/outside.rspot""#),
    ];

    // Act.
    let response = analyze(&definitions);

    // Assert.
    assert!(response.contains(r#""path":"rules/a.rspot","message":"Imports require relative paths""#));
}

#[test]
fn analyze_missing_entry_returns_definition_error() {
    // Arrange.
    let definitions = [];

    // Act.
    let response = analyze(&definitions);

    // Assert.
    assert!(response.contains(r#""path":"rules.rspot","message":"Cannot read definition 'rules.rspot'""#));
}

#[test]
fn analyze_excessive_import_depth_returns_diagnostic() {
    // Arrange.
    let definitions: Vec<_> = (0..129)
        .map(|index| (format!("{index}.rspot"), format!("import \"{}.rspot\"", index + 1)))
        .collect();
    let files: Vec<_> = definitions
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    let project = DefinitionProject {
        entry: "0.rspot",
        files: &files,
    };

    // Act.
    let response = execute_project("analyze", &project, &[]);

    // Assert.
    assert!(response.contains("Definition import nesting exceeds 128 files"));
}

#[test]
fn analyze_join_resolves_sources_from_separate_definitions() {
    // Arrange.
    let definitions = [
        (
            "rules.rspot",
            concat!(
                "import \"left.rspot\"\nimport \"right.rspot\"\n",
                "warn MISSING require Left.Item matching Right.Item on (file.dir) message \"missing\"",
            ),
        ),
        (
            "left.rspot",
            r#"source Left from "**/main.txt" { fact Item match "a" }"#,
        ),
        (
            "right.rspot",
            r#"source Right from "**/other.txt" { fact Item match "a" }"#,
        ),
    ];
    let project = DefinitionProject {
        entry: "rules.rspot",
        files: &definitions,
    };

    // Act.
    let response = execute_project("analyze", &project, &[("service/main.txt", "a")]);

    // Assert.
    assert!(response.contains(r#""ruleId":"MISSING""#));
}

#[test]
fn execute_tests_imported_source_runs_entry_expectation() {
    // Arrange.
    let definitions = [
        (
            "rules.rspot",
            "import \"checks.rspot\"\ntest \"imported\" on txt \"\"\"a\"\"\" expect A at 1",
        ),
        ("checks.rspot", RULES),
    ];
    let project = DefinitionProject {
        entry: "rules.rspot",
        files: &definitions,
    };

    // Act.
    let response = execute_project("test", &project, &[]);

    // Assert.
    assert_eq!(
        response,
        r#"{"ok":true,"result":[{"name":"imported","passed":true,"failure":null}]}"#
    );
}

#[test]
fn analyze_invalid_imported_derive_reports_originating_file() {
    // Arrange.
    // Depth-first import loading puts `left.rspot` at `files[0]`, before `rules.rspot`.
    let definitions = [
        (
            "rules.rspot",
            concat!(
                "import \"left.rspot\"\n",
                "derive Out.Row from Missing.Item join Left.Item on (name)",
            ),
        ),
        (
            "left.rspot",
            "source Left from \"**/*.txt\" { fact Item match name:ident }",
        ),
    ];

    // Act.
    let response = analyze(&definitions);

    // Assert.
    assert!(response.contains(r#""path":"rules.rspot""#) && response.contains("unknown source 'Missing'"));
}

#[test]
fn analyze_invalid_imported_cross_fact_reports_originating_file() {
    // Arrange.
    // Depth-first import loading puts `base.rspot` at `files[0]`, before `rules.rspot`.
    let definitions = [
        (
            "rules.rspot",
            concat!(
                "import \"base.rspot\"\n",
                "source Extra from \"**/*.txt\" {\n",
                "  fact Entry match name:ident {\n",
                "    bad = exists matching Missing.Row on (name)\n",
                "  }\n",
                "}",
            ),
        ),
        (
            "base.rspot",
            "source Base from \"**/*.txt\" { fact Item match name:ident }",
        ),
    ];

    // Act.
    let response = analyze(&definitions);

    // Assert.
    assert!(response.contains(r#""path":"rules.rspot""#) && response.contains("unknown source 'Missing'"));
}

#[test]
fn plan_imported_defines_reports_definitions_and_expansions() {
    // Arrange.
    let project = DefinitionProject {
        entry: "rules.rspot",
        files: &[
            (
                "rules.rspot",
                concat!(
                    "import \"helpers.rspot\"\n",
                    "source txt from \"*.txt\" {\n",
                    "  fact F per file {\n",
                    "    name = clean(file.name)\n",
                    "  }\n",
                    "}\n",
                ),
            ),
            ("helpers.rspot", "define clean(text) = text.lower().trim()\n"),
        ],
    };

    // Act.
    let response = execute_project("plan", &project, &[]);

    // Assert.
    assert!(response.contains(r#""name":"clean","params":["text"],"body":"text.lower().trim()""#));
    assert!(response.contains(r#""original":"clean(file.name)","expanded":"file.name.lower().trim()""#));
}

#[test]
fn analyze_imported_define_error_reports_originating_file() {
    // Arrange.
    let definitions = [
        ("rules.rspot", "import \"helpers.rspot\"\nsource txt from \"*.txt\" {}"),
        ("helpers.rspot", "define bad(x) = missing\n"),
    ];

    // Act.
    let response = analyze(&definitions);

    // Assert.
    assert!(response.contains(r#""path":"helpers.rspot""#));
    assert!(response.contains("unknown name 'missing' in definition 'bad'"));
}

#[test]
fn plan_imported_file_sets_reports_sets_and_resolved_sources() {
    // Arrange.
    let project = DefinitionProject {
        entry: "rules.rspot",
        files: &[
            (
                "rules.rspot",
                concat!(
                    "import \"sets.rspot\"\n",
                    "source Api from ProductionCode excluding \"**/Generated/**\" {}\n",
                ),
            ),
            (
                "sets.rspot",
                "files ProductionCode = \"**/*.cs\" excluding \"**/*Tests/**\"\n",
            ),
        ],
    };

    // Act.
    let response = execute_project("plan", &project, &[]);

    // Assert.
    assert!(
        response
            .contains(r#""fileSets":[{"name":"ProductionCode","includes":["**/*.cs"],"excludes":["**/*Tests/**"]}]"#)
    );
    assert!(response.contains(r#""fileSet":"ProductionCode""#));
    assert!(response.contains(r#""excludes":["**/*Tests/**","**/Generated/**"]"#));
}

#[test]
fn analyze_imported_shared_pattern_evaluates_rule() {
    // Arrange.
    let project = DefinitionProject {
        entry: "rules.rspot",
        files: &[
            (
                "rules.rspot",
                concat!(
                    "import \"patterns.rspot\"\n",
                    "source Api from \"*.cs\" {\n",
                    "  warn NO_CALL forbid call_expr message \"Avoid call.\"\n",
                    "}\n",
                ),
            ),
            (
                "patterns.rspot",
                concat!(
                    "pattern qual = ident (\".\" ident)*\n",
                    "pattern call_expr = qual parens\n",
                ),
            ),
        ],
    };

    // Act.
    let response = execute_project("analyze", &project, &[("a.cs", "Foo.Bar();")]);

    // Assert.
    assert!(response.contains(r#""ruleId":"NO_CALL""#));
}

#[test]
fn plan_imported_shared_patterns_reports_patterns() {
    // Arrange.
    let project = DefinitionProject {
        entry: "rules.rspot",
        files: &[
            (
                "rules.rspot",
                concat!(
                    "import \"patterns.rspot\"\n",
                    "source Api from \"*.cs\" {\n",
                    "  warn NO_QUAL forbid qual message \"no qual\"\n",
                    "}\n",
                ),
            ),
            ("patterns.rspot", "pattern qual = ident (\".\" ident)*\n"),
        ],
    };

    // Act.
    let response = execute_project("plan", &project, &[]);

    // Assert.
    assert!(
        response.contains(r#""patterns":[{"name":"qual","body":"qual = ident (\".\" ident)*"}]"#),
        "unexpected response: {response}"
    );
}

#[test]
fn analyze_invalid_imported_pattern_reports_originating_file() {
    // Arrange.
    let project = DefinitionProject {
        entry: "rules.rspot",
        files: &[
            ("rules.rspot", "import \"patterns.rspot\"\nsource Api from \"*.cs\" {}\n"),
            ("patterns.rspot", "pattern bad = missing\n"),
        ],
    };

    // Act.
    let response = execute_project("analyze", &project, &[]);

    // Assert.
    assert!(response.contains(r#""path":"patterns.rspot""#));
    assert!(response.contains("unknown pattern 'missing'"));
}

#[test]
fn analyze_imported_file_set_error_reports_originating_file() {
    // Arrange.
    let definitions = [
        ("rules.rspot", "import \"sources.rspot\"\n"),
        ("sources.rspot", "source Api from Missing {}\n"),
    ];

    // Act.
    let response = analyze(&definitions);

    // Assert.
    assert!(response.contains(r#""path":"sources.rspot""#));
    assert!(response.contains(r#""message":"unknown file set 'Missing'""#));
    assert!(response.contains(r#""span":{"start":16,"end":23}"#));
}
