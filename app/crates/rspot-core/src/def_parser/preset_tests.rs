// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Preset expansion and execution through public core APIs.
use crate::{Interner, SourceTable, Span, evaluate_source, lower_source, parse_definition};

fn matches(preset: &str, pattern: &str, input: &str) -> Vec<Span> {
    let definition =
        format!("source sample from \"*\" {{ preset {preset} warn FOUND forbid {pattern} message \"Found.\" }}");
    let ast = parse_definition(&definition).unwrap();
    let plan = lower_source(&ast, &mut Interner::new()).unwrap();
    let mut sources = SourceTable::new();
    let id = sources.add("sample", input);

    evaluate_source(&plan, sources.get(id))
        .unwrap()
        .into_iter()
        .map(|diagnostic| diagnostic.location.unwrap().span)
        .collect()
}

#[test]
fn parse_definition_unknown_preset_reports_name_span() {
    // Arrange.
    let source = r#"source x from "*" { preset ruby }"#;

    // Act.
    let error = parse_definition(source).unwrap_err();

    // Assert.
    assert_eq!(
        (error.message.as_str(), error.span),
        ("unknown language preset 'ruby'", Span::new(27, 31))
    );
}

#[test]
fn parse_definition_missing_preset_name_reports_closing_brace() {
    // Arrange.
    let source = r#"source x from "*" { preset }"#;

    // Act.
    let error = parse_definition(source).unwrap_err();

    // Assert.
    assert_eq!(error.span, Span::new(27, 28));
}

#[test]
fn parse_definition_duplicate_preset_reports_second_name() {
    // Arrange.
    let source = r#"source x from "*" { preset json preset json }"#;

    // Act.
    let error = parse_definition(source).unwrap_err();

    // Assert.
    assert_eq!(
        (error.message.as_str(), error.span),
        ("duplicate preset 'json'", Span::new(39, 43))
    );
}

#[test]
fn parse_definition_preset_after_pattern_preserves_declarations() {
    // Arrange.
    let source = r#"source x from "*" { pattern local = ident preset json }"#;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    assert_eq!(
        ast.pattern_decls
            .iter()
            .map(|pattern| pattern.name.as_str())
            .collect::<Vec<_>>(),
        ["local", "json_member"]
    );
}

#[test]
fn lower_source_preset_pattern_collision_reports_directive_span() {
    // Arrange.
    let source = r#"source x from "*" { pattern json_member = ident preset json }"#;
    let ast = parse_definition(source).unwrap();

    // Act.
    let error = lower_source(&ast, &mut Interner::new()).unwrap_err();

    // Assert.
    assert_eq!(error.span.slice(source), "json");
}

#[test]
fn lower_source_preset_and_explicit_definitions_produce_same_plan() {
    // Arrange.
    let cases = [
        ("json", include_str!("../../presets/json.rspot")),
        ("csharp", include_str!("../../presets/csharp.rspot")),
        ("python", include_str!("../../presets/python.rspot")),
    ];

    // Act.
    let equivalent = cases.map(|(name, explicit)| {
        let ast = parse_definition(&format!("source {name} from \"**/*\" {{ preset {name} }}")).unwrap();
        let mut expected = parse_definition(explicit).unwrap();

        expected.includes = ast.includes.clone();
        expected.presets = vec![name.to_string()];
        lower_source(&ast, &mut Interner::new()).unwrap() == lower_source(&expected, &mut Interner::new()).unwrap()
    });

    // Assert.
    assert_eq!(equivalent, [true; 3]);
}

#[test]
fn evaluate_source_json_member_matches_keys_without_skipping_strings() {
    // Arrange.
    let input = r#"{"key": "value"}"#;

    // Act.
    let spans = matches("json", "json_member", input);

    // Assert.
    assert_eq!(spans, [Span::new(1, 7)]);
}

#[test]
fn evaluate_source_csharp_skips_comments_and_string_forms() {
    // Arrange.
    let input = r#"// TODO
/* TODO */ "TODO\"TODO" @"TODO" 'TODO' TODO"#;

    // Act.
    let spans = matches("csharp", r#""TODO""#, input);

    // Assert.
    assert_eq!(spans, [Span::new(input.len() as u32 - 4, input.len() as u32)]);
}

#[test]
fn evaluate_source_csharp_interpolation_exposes_expression() {
    // Arrange.
    let input = r#"$"TODO {TODO}" $@"TODO {TODO}" @$"TODO {TODO}""#;

    // Act.
    let spans = matches("csharp", r#""TODO""#, input);

    // Assert.
    assert_eq!(spans, [Span::new(8, 12), Span::new(24, 28), Span::new(40, 44)]);
}

#[test]
fn evaluate_source_python_skips_comments_and_string_forms() {
    // Arrange.
    let input = "# TODO\n\"TODO\" 'TODO' \"\"\"TODO\nTODO\"\"\" '''TODO\nTODO''' TODO";

    // Act.
    let spans = matches("python", r#""TODO""#, input);

    // Assert.
    assert_eq!(spans, [Span::new(input.len() as u32 - 4, input.len() as u32)]);
}

#[test]
fn evaluate_source_without_preset_keeps_comment_text_visible() {
    // Arrange.
    let ast = parse_definition(r#"source x from "*" { warn FOUND forbid "TODO" message "Found." }"#).unwrap();
    let plan = lower_source(&ast, &mut Interner::new()).unwrap();
    let mut sources = SourceTable::new();
    let id = sources.add("sample.cs", "// TODO");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics[0].location.unwrap().span, Span::new(3, 7));
}
