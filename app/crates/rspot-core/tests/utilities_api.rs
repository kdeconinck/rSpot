// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! End-to-end characterization tests for core utilities, errors, presets, and `CompiledDefinition`.
use std::error::Error;

use rspot_core::{
    CompiledDefinition, DefLexError, ErrorOrigin, EvalError, Interner, LocatedLowerError, LowerError, SourceTable,
    Span, TestOutcome, parse_definition_file, version,
};

#[test]
fn version_matches_cargo_pkg_version() {
    // Arrange.
    let expected = env!("CARGO_PKG_VERSION");

    // Act.
    let actual = version();

    // Assert.
    assert_eq!(actual, expected);
}

#[test]
fn def_lex_error_display_formats_both_variants() {
    // Arrange.
    let unexpected = DefLexError::UnexpectedChar {
        ch: '@',
        span: Span::new(0, 1),
    };

    let unterminated = DefLexError::UnterminatedString { span: Span::new(2, 5) };

    // Act.
    let actual = (unexpected.to_string(), unterminated.to_string());

    // Assert.
    assert_eq!(
        actual,
        (
            "unexpected character '@'".to_string(),
            "unterminated string literal".to_string()
        )
    );
}

#[test]
fn lower_error_and_located_lower_error_display_and_error_trait() {
    // Arrange.
    let inner = LowerError::new("bad rule", Span::new(1, 4));
    let located = LocatedLowerError::new(ErrorOrigin::Define(2), inner.clone());

    // Act.
    let summary = (
        inner.to_string(),
        located.to_string(),
        located.origin,
        inner.source().is_none(),
        located.source().is_none(),
    );

    // Assert.
    assert_eq!(
        summary,
        (
            "bad rule".to_string(),
            "bad rule".to_string(),
            ErrorOrigin::Define(2),
            true,
            true
        )
    );
}

#[test]
fn eval_error_for_rule_and_for_subject_display_and_resolve_subject() {
    // Arrange.
    let mut interner = Interner::new();
    let rule_sym = interner.intern("RULE_A");
    let rule_err = EvalError::for_rule("a.txt".to_string(), Span::new(0, 2), rule_sym, "oops".to_string());
    let subj_err = EvalError::for_subject("b.txt".to_string(), Span::new(1, 3), "Item.x", "bad".to_string());

    // Act.
    let actual = (
        rule_err.display_subject(&interner),
        rule_err.to_string(),
        subj_err.display_subject(&interner),
        subj_err.to_string(),
    );

    // Assert.
    assert_eq!(
        actual,
        (
            "RULE_A",
            "a.txt: oops".to_string(),
            "Item.x",
            "b.txt: Item.x: bad".to_string(),
        )
    );
}

#[test]
fn compiled_definition_exposes_all_pipeline_helpers() {
    // Arrange.
    let definition = r#"
source txt from "**/*.txt" {
  fact Word match name:ident
  error DUP_WORD unique Word by (name) message "Dup {name}."
  warn NO_TODO forbid "TODO" message "Remove TODO."
}

test "Pass" on txt """
  TODO
""" expect NO_TODO at 1
"#;
    let parsed = parse_definition_file(definition).expect("definition should parse");
    let compiled = CompiledDefinition::compile(parsed.source.as_ref().expect("source")).expect("should compile");
    let mut sources = SourceTable::new();
    let id = sources.add("notes.txt", "TODO TODO");
    let file = sources.get(id);

    // Act.
    let tokens = compiled.tokenize(file);
    let report = compiled.parse(file).expect("parse should succeed");
    let facts = compiled.extract_facts(file).expect("extract should succeed");
    let unique = compiled.evaluate_unique(&facts).expect("unique should succeed");
    let diags = compiled.evaluate(file).expect("evaluate should succeed");
    let tests = compiled.run_tests(&parsed.tests);

    // Assert.
    assert!(
        compiled.source_name() == "txt"
            && compiled.interner().resolve(compiled.plan().name) == "txt"
            && tokens.len() == 2
            && !report.matches.is_empty()
            && facts.len() == 2
            && unique.len() == 1
            && diags.len() == 2
            && tests[0].outcome == TestOutcome::Passed
    );
}

#[test]
fn parse_definition_file_expands_all_bundled_presets() {
    // Arrange.
    let cases = [
        ("json", r#"source j from "*.json" { preset json }"#),
        ("csharp", r#"source cs from "*.cs" { preset csharp }"#),
        ("python", r#"source py from "*.py" { preset python }"#),
    ];

    // Act.
    let expanded: Vec<(&str, bool)> = cases
        .iter()
        .map(|(name, def)| (*name, parse_definition_file(def).is_ok()))
        .collect();

    // Assert.
    assert_eq!(expanded, vec![("json", true), ("csharp", true), ("python", true)]);
}

#[test]
fn parse_definition_file_unknown_preset_returns_error_at_directive_span() {
    // Arrange.
    let def = r#"source x from "*.x" { preset unknown_lang }"#;

    // Act.
    let err = parse_definition_file(def).expect_err("unknown preset should fail");

    // Assert.
    assert!(err.to_string().contains("unknown language preset 'unknown_lang'"));
}
