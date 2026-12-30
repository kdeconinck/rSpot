// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Import parsing through the public definition API.
use crate::{Span, parse_definition, parse_definition_file};

#[test]
fn parse_definition_import_only_reports_missing_local_source() {
    // Arrange.
    let source = r#"import "shared.rspot""#;

    // Act.
    let error = parse_definition(source).unwrap_err();

    // Assert.
    assert_eq!(error.message, "expected a local source block");
}

#[test]
fn parse_definition_file_import_only_preserves_path_and_span() {
    // Arrange.
    let source = r#"import "shared.rspot""#;

    // Act.
    let ast = parse_definition_file(source).unwrap();

    // Assert.
    assert_eq!(
        (ast.imports[0].value.as_str(), ast.imports[0].span),
        ("shared.rspot", Span::new(7, 21))
    );
}

#[test]
fn parse_definition_file_import_only_has_no_local_sources() {
    // Arrange.
    let source = r#"import "shared.rspot""#;

    // Act.
    let ast = parse_definition_file(source).unwrap();

    // Assert.
    assert_eq!(ast.all_sources().count(), 0);
}

#[test]
fn parse_definition_file_imports_around_sources_preserves_declaration_order() {
    // Arrange.
    let source = r#"import "a.rspot"; source txt from "*.txt" {} import "b.rspot""#;

    // Act.
    let ast = parse_definition_file(source).unwrap();

    // Assert.
    assert_eq!(
        ast.imports
            .iter()
            .map(|import| import.value.as_str())
            .collect::<Vec<_>>(),
        ["a.rspot", "b.rspot"]
    );
}

#[test]
fn parse_definition_file_escaped_import_unescapes_path() {
    // Arrange.
    let source = r#"import "a\\b.rspot""#;

    // Act.
    let ast = parse_definition_file(source).unwrap();

    // Assert.
    assert_eq!(ast.imports[0].value, "a\\b.rspot");
}

#[test]
fn parse_definition_file_unquoted_import_reports_path_span() {
    // Arrange.
    let source = "import shared";

    // Act.
    let error = parse_definition_file(source).unwrap_err();

    // Assert.
    assert_eq!(
        (error.message.as_str(), error.span),
        ("expected an import path string, found 'shared'", Span::new(7, 13))
    );
}

#[test]
fn parse_definition_file_missing_import_path_reports_eof_span() {
    // Arrange.
    let source = "import";

    // Act.
    let error = parse_definition_file(source).unwrap_err();

    // Assert.
    assert_eq!(error.span, Span::new(6, 6));
}

#[test]
fn parse_definition_file_empty_import_reports_string_span() {
    // Arrange.
    let source = r#"import """#;

    // Act.
    let error = parse_definition_file(source).unwrap_err();

    // Assert.
    assert_eq!(
        (error.message.as_str(), error.span),
        ("import path must not be empty", Span::new(7, 9))
    );
}

#[test]
fn parse_definition_file_empty_file_reports_eof_span() {
    // Arrange.
    let source = "";

    // Act.
    let error = parse_definition_file(source).unwrap_err();

    // Assert.
    assert_eq!(
        (error.message.as_str(), error.span),
        ("expected 'source', 'define', 'files', 'pattern', or 'import'", Span::new(0, 0))
    );
}
