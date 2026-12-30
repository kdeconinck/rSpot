// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Unit tests for the `.rspot` definition parser.
use super::parse_definition;
use crate::{Severity, Span};

const SAMPLE: &str = r#"
source txt from "**/*.txt" {
  warn NO_TODO
    forbid "TODO"
    message "Remove TODO."
}
"#;

#[test]
fn parse_definition_valid_source_sets_name() {
    // Arrange.
    let source = SAMPLE;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    assert_eq!(ast.name, "txt");
}

#[test]
fn parse_definition_valid_source_sets_includes() {
    // Arrange.
    let source = SAMPLE;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    assert_eq!(ast.includes, vec!["**/*.txt"]);
}

#[test]
fn parse_definition_multiple_from_globs_sets_all_includes() {
    // Arrange.
    let source = r#"source notes from "**/*.txt", "**/*.md" {}"#;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    assert_eq!(ast.includes, vec!["**/*.txt", "**/*.md"]);
}

#[test]
fn parse_definition_excluding_clause_sets_excludes() {
    // Arrange.
    let source = r#"source notes from "**/*.txt" excluding "**/gen/**", "**/tmp/**" {}"#;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    assert_eq!(ast.excludes, vec!["**/gen/**", "**/tmp/**"]);
}

#[test]
fn parse_definition_ignore_comments_parses_line_and_block_specs() {
    // Arrange.
    let source = r##"source cs from "**/*.cs" { ignore comments "//", "#", "/*".."*/" }"##;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    assert_eq!(ast.comments.len(), 3);
}

#[test]
fn parse_definition_ignore_comments_block_marker_preserves_delimiters() {
    // Arrange.
    let source = r#"source cs from "**/*.cs" { ignore comments "/*".."*/" }"#;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    assert!(matches!(
        &ast.comments[0],
        crate::CommentSpecAst::Block { start, end } if start.value == "/*" && end.value == "*/"
    ));
}

#[test]
fn parse_definition_ignore_comments_except_parses_line_and_block_exceptions() {
    // Arrange.
    let source = r#"source rs from "**/*.rs" { ignore comments "//", "/*".."*/" except "///", "/**".."*/" }"#;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    assert_eq!(ast.comments.len(), 2);
    assert_eq!(ast.comment_exceptions.len(), 2);
    assert!(matches!(
        &ast.comment_exceptions[0],
        crate::CommentSpecAst::Line { prefix } if prefix.value == "///"
    ));
    assert!(matches!(
        &ast.comment_exceptions[1],
        crate::CommentSpecAst::Block { start, end } if start.value == "/**" && end.value == "*/"
    ));
}

#[test]
fn parse_definition_ignore_strings_parses_single_and_paired_delimiters() {
    // Arrange.
    let source = r#"source cs from "**/*.cs" { ignore strings "\"", "@\"".."\"", "`" }"#;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    assert_eq!(ast.strings.len(), 3);
}

#[test]
fn parse_definition_ignore_strings_paired_delimiter_preserves_end() {
    // Arrange.
    let source = r#"source cs from "**/*.cs" { ignore strings "@\"".."\"" }"#;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    assert_eq!(
        (
            ast.strings[0].start.value.as_str(),
            ast.strings[0].end.as_ref().map(|lit| lit.value.as_str())
        ),
        ("@\"", Some("\""))
    );
}

#[test]
fn parse_definition_ignore_strings_except_parses_interpolation() {
    // Arrange.
    let source = r#"source cs from "**/*.cs" { ignore strings "\"" except "$\"".."{" }"#;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    assert_eq!(
        (
            ast.interpolations[0].prefix.value.as_str(),
            ast.interpolations[0].expr_open.value.as_str()
        ),
        ("$\"", "{")
    );
}

#[test]
fn parse_definition_ignore_unknown_kind_returns_error() {
    // Arrange.
    let source = r#"source cs from "**/*.cs" { ignore whitespace " " }"#;

    // Act.
    let err = parse_definition(source).unwrap_err();

    // Assert.
    assert_eq!(err.message, "expected 'comments' or 'strings', found 'whitespace'");
}

#[test]
fn parse_definition_trailing_comma_in_from_returns_error() {
    // Arrange.
    let source = r#"source notes from "**/*.txt", {}"#;

    // Act.
    let err = parse_definition(source).unwrap_err();

    // Assert.
    assert_eq!(err.message, "expected a file glob string, found '{'");
}

#[test]
fn parse_definition_valid_rule_sets_severity() {
    // Arrange.
    let source = SAMPLE;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    assert_eq!(ast.rules[0].severity, Severity::Warn);
}

#[test]
fn parse_definition_valid_rule_sets_id() {
    // Arrange.
    let source = SAMPLE;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    assert_eq!(ast.rules[0].id, "NO_TODO");
}

#[test]
fn parse_definition_valid_rule_sets_literal() {
    // Arrange.
    let source = SAMPLE;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    assert!(matches!(
        &ast.rules[0].pattern[0],
        crate::PatternItemAst::Literal(lit) if lit.value == "TODO"
    ));
}

#[test]
fn parse_definition_sequence_forbid_parses_all_literals() {
    // Arrange.
    let source = r#"source js from "*.js" { warn NO_LOG forbid "console" "." "log" message "Avoid console.log." }"#;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    let values: Vec<&str> = ast.rules[0]
        .pattern
        .iter()
        .filter_map(|item| match item {
            crate::PatternItemAst::Literal(lit) => Some(lit.value.as_str()),
            _ => None,
        })
        .collect();

    assert_eq!(values, vec!["console", ".", "log"]);
}

#[test]
fn parse_definition_builtin_tokens_parse_all_classes() {
    // Arrange.
    let source = r#"source x from "*.x" { warn R forbid ident int str newline message "m" }"#;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    let kinds: Vec<crate::BuiltinToken> = ast.rules[0]
        .pattern
        .iter()
        .filter_map(|item| match item {
            crate::PatternItemAst::Builtin { kind, .. } => Some(*kind),
            _ => None,
        })
        .collect();

    assert_eq!(
        kinds,
        vec![
            crate::BuiltinToken::Ident,
            crate::BuiltinToken::Int,
            crate::BuiltinToken::Str,
            crate::BuiltinToken::Newline,
        ]
    );
}

#[test]
fn parse_definition_rule_excluding_sets_rule_excludes() {
    // Arrange.
    let source =
        r#"source txt from "**/*.txt" { warn NO_TODO forbid "TODO" excluding "**/gen/**", "*.tmp" message "m" }"#;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    assert_eq!(ast.rules[0].excludes, vec!["**/gen/**", "*.tmp"]);
}

#[test]
fn parse_definition_where_precedence_binds_and_tighter_than_or() {
    // Arrange.
    let source = r#"source x from "*.x" { warn R forbid a:int where a == 1 || a > 2 && a <= 5 message "m" }"#;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    assert!(matches!(
        &ast.rules[0].filter,
        Some(crate::ExprAst::Or(_, rhs)) if matches!(rhs.as_ref(), crate::ExprAst::And(_, _))
    ));
}

#[test]
fn parse_definition_why_clause_parses_optional_explanation() {
    // Arrange.
    let source =
        r#"source x from "*.x" { warn R forbid target:ident message "Bad '{target}'." why "Avoid '{target}'." }"#;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    assert_eq!(
        ast.rules[0].why.as_ref().map(|lit| lit.value.as_str()),
        Some("Avoid '{target}'.")
    );
}

#[test]
fn parse_definition_named_capture_parses_capture_node() {
    // Arrange.
    let source = r#"source x from "*.x" { warn R forbid target:ident message "m" }"#;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    assert!(matches!(
        &ast.rules[0].pattern[0],
        crate::PatternItemAst::Capture { name, .. } if name == "target"
    ));
}

#[test]
fn parse_definition_pattern_declaration_parses_name_and_body() {
    // Arrange.
    let source = r#"source x from "*.x" { pattern qual = ident ("." ident)* warn R forbid qual message "m" }"#;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    assert_eq!(ast.pattern_decls[0].name, "qual");
}

#[test]
fn parse_definition_alternation_and_quantifiers_parse_combinators() {
    // Arrange.
    let source = r#"source x from "*.x" { warn R forbid ("A" | "B") "c"? "d"* "e"+ message "m" }"#;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    let pattern = &ast.rules[0].pattern;

    assert!(
        matches!(&pattern[0], crate::PatternItemAst::Alt(_))
            && matches!(&pattern[1], crate::PatternItemAst::Optional(_))
            && matches!(&pattern[2], crate::PatternItemAst::ZeroOrMore(_))
            && matches!(&pattern[3], crate::PatternItemAst::OneOrMore(_))
    );
}

#[test]
fn parse_definition_ellipsis_parses_skip_item() {
    // Arrange.
    let source = r#"source x from "*.x" { warn R forbid "(" ... ")" message "m" }"#;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    assert!(matches!(
        ast.rules[0].pattern[1],
        crate::PatternItemAst::Ellipsis { .. }
    ));
}

#[test]
fn parse_definition_paired_delimiter_tokens_parse_all_kinds() {
    // Arrange.
    let source = r#"source x from "*.x" { warn R forbid parens braces brackets message "m" }"#;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    let kinds: Vec<crate::BuiltinToken> = ast.rules[0]
        .pattern
        .iter()
        .filter_map(|item| match item {
            crate::PatternItemAst::Builtin { kind, .. } => Some(*kind),
            _ => None,
        })
        .collect();

    assert_eq!(
        kinds,
        vec![
            crate::BuiltinToken::Parens,
            crate::BuiltinToken::Braces,
            crate::BuiltinToken::Brackets,
        ]
    );
}

#[test]
fn parse_definition_custom_token_parses_ranges_negation_and_quantifiers() {
    // Arrange.
    let source = r#"source x from "*.x" { token hex = ('0'..'9' | 'a'..'f')+ token rest = (~'\n')* }"#;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    assert_eq!(ast.token_decls.len(), 2);
}

#[test]
fn parse_definition_valid_rule_unescapes_message() {
    // Arrange.
    let source = r#"source txt from "*.txt" { error R forbid "x" message "Say \"hi\"" }"#;

    // Act.
    let ast = parse_definition(source).unwrap();

    // Assert.
    assert_eq!(ast.rules[0].message.value, "Say \"hi\"");
}

#[test]
fn parse_definition_invalid_severity_reports_exact_span() {
    // Arrange.
    let source = r#"source txt from "*.txt" { urgent R forbid "x" message "m" }"#;

    // Act.
    let err = parse_definition(source).unwrap_err();

    // Assert.
    assert_eq!(err.span, Span::new(26, 32));
}

#[test]
fn parse_definition_empty_in_list_reports_exact_span() {
    // Arrange.
    let source = r#"source x from "*.x" { warn R forbid p:ident where p in () message "m" }"#;

    // Act.
    let err = parse_definition(source).unwrap_err();

    // Assert.
    assert_eq!(err.span, Span::new(56, 57));
}

#[test]
fn parse_definition_missing_closing_brace_reports_eof_span() {
    // Arrange.
    let source = r#"source txt from "*.txt" {"#;

    // Act.
    let err = parse_definition(source).unwrap_err();

    // Assert.
    assert_eq!(err.span, Span::new(25, 25));
}

#[test]
fn parse_definition_trailing_token_reports_exact_span() {
    // Arrange.
    let source = r#"source txt from "*.txt" {} extra"#;

    // Act.
    let err = parse_definition(source).unwrap_err();

    // Assert.
    assert_eq!(err.span, Span::new(27, 32));
}

#[test]
fn parse_definition_lex_error_preserves_span() {
    // Arrange.
    let source = "source @";

    // Act.
    let err = parse_definition(source).unwrap_err();

    // Assert.
    assert_eq!(err.span, Span::new(7, 8));
}

#[test]
fn parse_definition_file_rule_expectation_sets_name_and_source() {
    // Arrange.
    let source = r#"
source txt from "**/*.txt" {
  warn NO_TODO forbid "TODO" message "Remove TODO."
}

test "Flags TODO" on txt """
  ok
  TODO
""" expect NO_TODO at 2
"#;

    // Act.
    let file = super::parse_definition_file(source).unwrap();

    // Assert.
    assert_eq!(
        (file.tests[0].name.as_str(), file.tests[0].source_name.as_str()),
        ("Flags TODO", "txt")
    );
}

#[test]
fn parse_definition_file_dedents_triple_quoted_input() {
    // Arrange.
    let source = r#"
source txt from "**/*.txt" {
  warn NO_TODO forbid "TODO" message "Remove TODO."
}

test "Flags TODO" on txt """
  ok
    TODO
""" expect NO_TODO at 2
"#;

    // Act.
    let file = super::parse_definition_file(source).unwrap();

    // Assert.
    assert_eq!(file.tests[0].input, "ok\n  TODO");
}

#[test]
fn parse_definition_file_expect_rule_at_parses_rule_and_line() {
    // Arrange.
    let source = r#"
source txt from "**/*.txt" {
  warn NO_TODO forbid "TODO" message "Remove TODO."
}

test "Flags TODO" on txt """
  TODO
""" expect NO_TODO at 1
"#;

    // Act.
    let file = super::parse_definition_file(source).unwrap();

    // Assert.
    assert!(matches!(
        &file.tests[0].expect,
        crate::TestExpectAst::RuleAt { rule_id, line: 1, .. } if rule_id == "NO_TODO"
    ));
}

#[test]
fn parse_definition_file_expect_none_parses_none_variant() {
    // Arrange.
    let source = r#"
source txt from "**/*.txt" {
  warn NO_TODO forbid "TODO" message "Remove TODO."
}

test "Allows clean input" on txt """
  all good
""" expect none
"#;

    // Act.
    let file = super::parse_definition_file(source).unwrap();

    // Assert.
    assert_eq!(file.tests[0].expect, crate::TestExpectAst::None);
}

#[test]
fn parse_definition_file_zero_line_number_returns_error() {
    // Arrange.
    let source = r#"
source txt from "*.txt" {}
test "Bad line" on txt """
  x
""" expect R at 0
"#;

    // Act.
    let err = super::parse_definition_file(source).unwrap_err();

    // Assert.
    assert_eq!(err.message, "line numbers must be >= 1");
}

#[test]
fn parse_definition_file_multi_file_test_parses_files_and_expect() {
    // Arrange.
    let source = r#"
source a from "*.a" {}
source b from "*.b" {}

test "Cross-file" {
  file "one.a" = """
    hello
  """;
  file "two.b" = """
    world
  """;
  expect MISSING at 1
}
"#;

    // Act.
    let file = super::parse_definition_file(source).unwrap();

    // Assert.
    assert_eq!(file.multi_tests.len(), 1);
    assert_eq!(file.multi_tests[0].name, "Cross-file");
    assert_eq!(file.multi_tests[0].files.len(), 2);
    assert_eq!(file.multi_tests[0].files[0].path, "one.a");
    assert_eq!(file.multi_tests[0].files[0].input, "hello");
    assert_eq!(file.multi_tests[0].files[1].path, "two.b");
    assert!(matches!(
        &file.multi_tests[0].expect,
        crate::TestExpectAst::RuleAt { rule_id, line: 1, .. } if rule_id == "MISSING"
    ));
}

#[test]
fn parse_definition_unique_with_dotted_key_parses_metadata_field() {
    // Arrange.
    let source = r#"
source policy from "**/*.policy" {
  fact Rule match "rule" name:ident
  error DUP_RULE
    unique Rule by (file.dir, name)
    message "Duplicate '{name}' in '{file.dir}'."
}
"#;

    // Act.
    let parsed = parse_definition(source).unwrap();
    let keys: Vec<&str> = parsed.unique_rules[0].keys.iter().map(|k| k.value.as_str()).collect();

    // Assert.
    assert_eq!(keys, vec!["file.dir", "name"]);
}

#[test]
fn parse_definition_file_multi_file_test_without_files_returns_error() {
    // Arrange.
    let source = r#"
source a from "*.a" {}
test "Empty" {
  expect none
}
"#;

    // Act.
    let err = super::parse_definition_file(source).unwrap_err();

    // Assert.
    assert_eq!(
        err.message,
        "expected at least one 'file' entry in multi-file test block"
    );
}

#[test]
fn parse_definition_lookahead_and_lookbehind_parse_assertions() {
    // Arrange.
    let source = r#"
source s from "*.s" {
  warn R
    forbid not preceded by "unsafe" "allow" not followed by ("if" | "else")
    message "m"
}
"#;

    // Act.
    let parsed = parse_definition(source).unwrap();
    let pattern = &parsed.rules[0].pattern;

    // Assert.
    assert!(
        matches!(pattern[0], crate::PatternItemAst::Lookbehind { negated: true, .. })
            && matches!(pattern[1], crate::PatternItemAst::Literal(_))
            && matches!(pattern[2], crate::PatternItemAst::Lookahead { negated: true, .. })
    );
}

#[test]
fn parse_definition_positive_lookahead_and_lookbehind_parse_unnegated() {
    // Arrange.
    let source = r#"
source s from "*.s" {
  warn R
    forbid preceded by "pub" "fn" followed by ident
    message "m"
}
"#;

    // Act.
    let parsed = parse_definition(source).unwrap();
    let pattern = &parsed.rules[0].pattern;

    // Assert.
    assert!(
        matches!(pattern[0], crate::PatternItemAst::Lookbehind { negated: false, .. })
            && matches!(pattern[2], crate::PatternItemAst::Lookahead { negated: false, .. })
    );
}

#[test]
fn parse_definition_assertion_without_inner_item_returns_error() {
    // Arrange.
    let source = r#"
source s from "*.s" {
  warn R forbid "allow" not followed by message "m"
}
"#;

    // Act.
    let err = parse_definition(source).unwrap_err();

    // Assert.
    assert_eq!(err.message, "expected a pattern item after 'not followed by'");
}

#[test]
fn parse_definition_assertion_words_remain_valid_capture_names() {
    // Arrange.
    let source = r#"
source s from "*.s" {
  warn R forbid not:ident followed:ident by:ident message "m"
}
"#;

    // Act.
    let parsed = parse_definition(source).unwrap();
    let names: Vec<&str> = parsed.rules[0]
        .pattern
        .iter()
        .filter_map(|item| match item {
            crate::PatternItemAst::Capture { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();

    // Assert.
    assert_eq!(names, vec!["not", "followed", "by"]);
}

#[test]
fn parse_definition_quantifiers_parse_all_any_and_none() {
    // Arrange.
    let source = r#"
source s from "*.s" {
  warn R
    forbid body:braces
    where all a in body by ";" (a != "")
      && any b in body by ";" (b == "x")
      && none c in body by ";" (c == "y")
    message "m"
}
"#;

    // Act.
    let parsed = parse_definition(source).unwrap();

    // Assert.
    assert!(matches!(
        parsed.rules[0].filter,
        Some(crate::ExprAst::And(ref left, ref right))
            if matches!(left.as_ref(), crate::ExprAst::And(_, _))
                && matches!(right.as_ref(), crate::ExprAst::Quantify { kind: crate::QuantifierKind::None, .. })
    ));
}

#[test]
fn parse_definition_item_and_item_count_parse_as_expressions() {
    // Arrange.
    let source = r#"
source s from "*.s" {
  warn R
    forbid body:braces
    where item_count(body, ";") == 2 && item(body, ";", -1) == "return"
    message "m"
}
"#;

    // Act.
    let parsed = parse_definition(source).unwrap();

    // Assert.
    assert!(matches!(
        parsed.rules[0].filter,
        Some(crate::ExprAst::And(ref left, ref right))
            if matches!(left.as_ref(), crate::ExprAst::Compare { left: inner, .. }

                if matches!(inner.as_ref(), crate::ExprAst::ItemCount { .. }))
                && matches!(right.as_ref(), crate::ExprAst::Compare { left: inner, .. }

                if matches!(inner.as_ref(), crate::ExprAst::Item { .. }))
    ));
}

#[test]
fn parse_definition_quantifier_and_item_words_remain_valid_captures() {
    // Arrange.
    let source = r#"
source s from "*.s" {
  warn R forbid all:ident any:ident none:ident item:ident item_count:ident has_comment:ident
    where item == "x" message "m"
}
"#;

    // Act.
    let parsed = parse_definition(source).unwrap();

    // Assert.
    assert!(matches!(
        parsed.rules[0].filter,
        Some(crate::ExprAst::Compare { left: ref inner, .. })
            if matches!(inner.as_ref(), crate::ExprAst::Capture { name, .. } if name == "item")
    ));
}

#[test]
fn parse_definition_has_comment_call_produces_has_comment_ast() {
    // Arrange.
    let source = r#"
source s from "*.s" {
  warn R forbid block:braces where !has_comment(block) message "m"
}
"#;

    // Act.
    let parsed = parse_definition(source).unwrap();

    // Assert.
    assert!(matches!(
        parsed.rules[0].filter,
        Some(crate::ExprAst::Not(ref inner))
            if matches!(inner.as_ref(), crate::ExprAst::HasComment { target, .. } if target == "block")
    ));
}

#[test]
fn parse_definition_quantify_pattern_produces_quantify_pattern_ast() {
    // Arrange.
    let source = r#"
source s from "*.s" {
  warn R forbid block:braces
    where none u in block matching (k:ident ";") (u.k == "bad")
    message "m"
}
"#;

    // Act.
    let parsed = parse_definition(source).unwrap();

    // Assert.
    assert!(matches!(
        parsed.rules[0].filter,
        Some(crate::ExprAst::QuantifyPattern {
            kind: crate::QuantifierKind::None,
            ref var,
            ref target,
            ..
        }) if var == "u" && target == "block"
    ));
}

#[test]
fn parse_definition_reads_concat_and_format_and_resolve_expressions() {
    // Arrange.
    let source = r#"
source s from "*.s" {
  fact C match k:ident v:str
  fact R match a:ident b:ident {
    joined = a + "/" + b
    templated = format("{a}/{b}")
    expanded = resolve(b, matching s.C on (k), v, "${", "}")
  }
}
"#;

    // Act.
    let parsed = parse_definition(source).unwrap();
    let computed = &parsed.fact_decls[1].computed;

    // Assert.
    assert!(matches!(computed[0].expr, crate::ExprAst::Concat(..)));
    assert!(matches!(computed[1].expr, crate::ExprAst::Format { .. }));
    assert!(matches!(computed[2].expr, crate::ExprAst::Resolve { .. }));
}

#[test]
fn parse_definition_format_and_resolve_words_remain_valid_captures() {
    // Arrange.
    let source = r#"
source s from "*.s" {
  warn R forbid format:ident resolve:ident where format == "x" message "m"
}
"#;

    // Act.
    let parsed = parse_definition(source).unwrap();

    // Assert.
    assert!(matches!(
        parsed.rules[0].filter,
        Some(crate::ExprAst::Compare { left: ref inner, .. })
            if matches!(inner.as_ref(), crate::ExprAst::Capture { name, .. } if name == "format")
    ));
}

#[test]
fn parse_definition_rejects_multiple_keys_in_resolve_on_clause() {
    // Arrange.
    let source = r#"
source s from "*.s" {
  fact C match a:ident b:ident v:str
  fact R match p:str {
    out = resolve(p, matching s.C on (a, b), v)
  }
}
"#;

    // Act.
    let err = parse_definition(source).unwrap_err();

    // Assert.
    assert!(err.message.contains("')'"), "got: {}", err.message);
}

#[test]
fn parse_definition_rule_tags_deduplicates_preserving_order() {
    // Arrange.
    let source = r#"
source s from "*.s" {
  warn R forbid "x" message "m" tags "security", "ci", "security"
}
"#;

    // Act.
    let parsed = parse_definition(source).unwrap();

    // Assert.
    assert_eq!(parsed.rules[0].tags, vec!["security", "ci"]);
}

#[test]
fn parse_definition_empty_rule_tag_returns_error() {
    // Arrange.
    let source = r#"
source s from "*.s" {
  warn R forbid "x" message "m" tags ""
}
"#;

    // Act.
    let err = parse_definition(source).unwrap_err();

    // Assert.
    assert_eq!(err.message, "tag name cannot be empty");
}

#[test]
fn parse_definition_file_tags_on_join_group_and_query_rules() {
    // Arrange.
    let source = r#"
source A from "*.a" { fact F match "x" }
source B from "*.b" { fact G match "x" }
warn J require A.F matching B.G on (file.dir) message "m" tags "join"
warn GR group A.F by (file.dir) where count() > 1 message "m" tags "group"
warn Q for each r in A.F message "m" tags "query"
"#;

    // Act.
    let parsed = super::parse_definition_file(source).unwrap();

    // Assert.
    assert_eq!(parsed.join_rules[0].tags, vec!["join"]);
    assert_eq!(parsed.group_rules[0].tags, vec!["group"]);
    assert_eq!(parsed.query_rules[0].tags, vec!["query"]);
}

#[test]
fn parse_definition_file_define_only_parses_zero_and_multiple_params() {
    // Arrange.
    let source = r#"
define sep() = "/"
define join_two(a, b) = a + sep() + b
"#;

    // Act.
    let parsed = super::parse_definition_file(source).unwrap();

    // Assert.
    assert_eq!(parsed.defines.len(), 2);
    assert_eq!(parsed.defines[0].name, "sep");
    assert!(parsed.defines[0].params.is_empty());
    assert_eq!(parsed.defines[1].name, "join_two");
    let params: Vec<&str> = parsed.defines[1].params.iter().map(|p| p.value.as_str()).collect();

    assert_eq!(params, vec!["a", "b"]);
}

#[test]
fn parse_definition_file_define_call_supports_chained_string_method() {
    // Arrange.
    let source = r#"
define clean(text) = text.trim()
source s from "*.s" {
  fact F per file {
    out = clean(file.name).lower()
  }
}
"#;

    // Act.
    let parsed = super::parse_definition_file(source).unwrap();

    // Assert.
    assert!(matches!(
        &parsed.source.unwrap().fact_decls[0].computed[0].expr,
        crate::ExprAst::Call {
            receiver,
            method: crate::StringMethod::Lower,
            ..
        } if matches!(
            receiver.as_ref(),
            crate::ExprAst::CallDefine { name, args, .. } if name == "clean" && args.len() == 1
        )
    ));
}

#[test]
fn parse_definition_file_define_and_def_names_remain_usable_as_identifiers() {
    // Arrange.
    let source = r#"
define helper(text) = text.lower()
source s from "*.s" {
  fact define match helper:ident {
    define = helper(helper)
  }
  warn R forbid define:ident where define == "x" message "m"
}
"#;

    // Act.
    let parsed = super::parse_definition_file(source).unwrap();
    let src = parsed.source.unwrap();

    // Assert.
    assert_eq!(src.fact_decls[0].name, "define");
    assert_eq!(src.fact_decls[0].computed[0].name, "define");
    assert!(matches!(
        &src.fact_decls[0].computed[0].expr,
        crate::ExprAst::CallDefine { name, args, .. }

            if name == "helper"
                && matches!(args.as_slice(), [crate::ExprAst::Capture { name: arg, .. }] if arg == "helper")
    ));
    assert!(matches!(
        &src.rules[0].filter,
        Some(crate::ExprAst::Compare { left, .. })
            if matches!(left.as_ref(), crate::ExprAst::Capture { name, .. } if name == "define")
    ));
}

#[test]
fn parse_definition_file_files_only_is_valid() {
    // Arrange.
    let source = r#"files ProductionCode = "**/*.cs" excluding "**/obj/**", "**/bin/**""#;

    // Act.
    let parsed = super::parse_definition_file(source).unwrap();

    // Assert.
    assert_eq!(parsed.file_sets.len(), 1);
    assert_eq!(parsed.file_sets[0].name, "ProductionCode");
    assert_eq!(parsed.file_sets[0].includes, vec!["**/*.cs"]);
    assert_eq!(parsed.file_sets[0].excludes, vec!["**/obj/**", "**/bin/**"]);
}

#[test]
fn parse_definition_file_patterns_only_is_valid() {
    // Arrange.
    let source = r#"pattern qual = ident ("." ident)*"#;

    // Act.
    let parsed = super::parse_definition_file(source).unwrap();

    // Assert.
    assert_eq!(parsed.patterns.len(), 1);
    assert_eq!(parsed.patterns[0].name, "qual");
}

#[test]
fn parse_definition_file_top_level_pattern_terminates_before_source() {
    // Arrange.
    let source = r#"
pattern qual = ident
source Api from "*.cs" {
  warn R forbid qual message "m"
}
"#;

    // Act.
    let parsed = super::parse_definition_file(source).unwrap();

    // Assert.
    assert_eq!(parsed.patterns.len(), 1);
    assert!(parsed.source.is_some());
}

#[test]
fn parse_definition_file_source_from_file_set_preserves_reference_and_excludes() {
    // Arrange.
    let source = r#"
files ProductionCode = "**/*.cs"
source Api from ProductionCode excluding "**/Generated/**" {}
"#;

    // Act.
    let parsed = super::parse_definition_file(source).unwrap();
    let src = parsed.source.unwrap();

    // Assert.
    assert_eq!(
        src.file_set.as_ref().map(|lit| lit.value.as_str()),
        Some("ProductionCode")
    );
    assert!(src.includes.is_empty());
    assert_eq!(src.excludes, vec!["**/Generated/**"]);
}

#[test]
fn parse_definition_file_source_mixing_file_set_and_glob_reports_comma_span() {
    // Arrange.
    let source = r#"source Api from ProductionCode, "**/*.cs" {}"#;

    // Act.
    let err = super::parse_definition_file(source).unwrap_err();

    // Assert.
    assert_eq!(err.message, "expected '{', found ','");
    assert_eq!(err.span, crate::Span::new(30, 31));
}

#[test]
fn parse_definition_file_files_remains_usable_as_capture_field_and_fact_name() {
    // Arrange.
    let source = r#"
source s from "*.s" {
  fact files match files:ident {
    files = files
  }
  warn R for each f in files where f.files == "x" message "{f.files}"
}
"#;

    // Act.
    let parsed = super::parse_definition_file(source).unwrap();
    let src = parsed.source.unwrap();

    // Assert.
    assert_eq!(src.fact_decls[0].name, "files");
    assert_eq!(src.fact_decls[0].computed[0].name, "files");
    assert_eq!(src.fact_rules[0].fact_name, "files");
}

#[test]
fn parse_definition_fix_replace_diagnostic_span_sets_action() {
    // Arrange.
    let source = r#"
source s from "*.s" {
  warn R forbid "a" message "m" fix "b"
}
"#;

    // Act.
    let ast = parse_definition(source).unwrap();
    let fix = ast.rules[0].fix.as_ref().unwrap();

    // Assert.
    assert!(matches!(
        &fix.action,
        crate::FixActionAst::Replace { target: None, template } if template.value == "b"
    ));
}

#[test]
fn parse_definition_fix_replace_capture_sets_target_and_template() {
    // Arrange.
    let source = r#"
source s from "*.s" {
  warn R forbid verb:ident message "m" fix verb with "{verb.lower()}"
}
"#;

    // Act.
    let ast = parse_definition(source).unwrap();
    let fix = ast.rules[0].fix.as_ref().unwrap();

    // Assert.
    assert!(matches!(
        &fix.action,
        crate::FixActionAst::Replace {
            target: Some(target),
            template,
        } if target.value == "verb" && template.value == "{verb.lower()}"
    ));
}

#[test]
fn parse_definition_fix_before_sets_insert_action() {
    // Arrange.
    let source = r#"
source s from "*.s" {
  warn R forbid next:ident message "m" fix before next " "
}
"#;

    // Act.
    let ast = parse_definition(source).unwrap();
    let fix = ast.rules[0].fix.as_ref().unwrap();

    // Assert.
    assert!(matches!(
        &fix.action,
        crate::FixActionAst::Before {
            target: Some(target),
            template,
        } if target.value == "next" && template.value == " "
    ));
}

#[test]
fn parse_definition_fix_after_without_target_sets_insert_action() {
    // Arrange.
    let source = r#"
source s from "*.s" {
  warn R forbid "a" message "m" fix after "\n"
}
"#;

    // Act.
    let ast = parse_definition(source).unwrap();
    let fix = ast.rules[0].fix.as_ref().unwrap();

    // Assert.
    assert!(matches!(
        &fix.action,
        crate::FixActionAst::After { target: None, template } if template.value == "\n"
    ));
}

#[test]
fn parse_definition_fix_delete_without_target_stops_before_tags() {
    // Arrange.
    let source = r#"
source s from "*.s" {
  warn R forbid ";" message "m" fix delete tags "style"
}
"#;

    // Act.
    let ast = parse_definition(source).unwrap();
    let rule = &ast.rules[0];

    // Assert.
    assert!(matches!(
        &rule.fix.as_ref().unwrap().action,
        crate::FixActionAst::Delete { target: None }
    ));
    assert_eq!(rule.tags, vec!["style"]);
}

#[test]
fn parse_definition_fix_delete_capture_sets_target() {
    // Arrange.
    let source = r#"
source s from "*.s" {
  warn R forbid semi:";" message "m" fix delete semi tags "style"
}
"#;

    // Act.
    let ast = parse_definition(source).unwrap();
    let rule = &ast.rules[0];

    // Assert.
    assert!(matches!(
        &rule.fix.as_ref().unwrap().action,
        crate::FixActionAst::Delete { target: Some(target) } if target.value == "semi"
    ));
    assert_eq!(rule.tags, vec!["style"]);
}

#[test]
fn parse_definition_fix_contextual_capture_with_replace_keeps_capture_name() {
    // Arrange.
    let source = r#"
source s from "*.s" {
  warn R forbid delete:ident message "m" fix delete with "remove"
}
"#;

    // Act.
    let ast = parse_definition(source).unwrap();
    let fix = ast.rules[0].fix.as_ref().unwrap();

    // Assert.
    assert!(matches!(
        &fix.action,
        crate::FixActionAst::Replace {
            target: Some(target),
            template,
        } if target.value == "delete" && template.value == "remove"
    ));
}

#[test]
fn parse_definition_fix_triple_string_dedents_template() {
    // Arrange.
    let source = "source s from \"*.s\" {\n  warn R forbid \"a\" message \"m\" fix \"\"\"\n    b\n    c\n  \"\"\"\n}";

    // Act.
    let ast = parse_definition(source).unwrap();
    let fix = ast.rules[0].fix.as_ref().unwrap();

    // Assert.
    assert!(matches!(
        &fix.action,
        crate::FixActionAst::Replace { target: None, template } if template.value == "b\nc"
    ));
}

#[test]
fn parse_definition_fix_after_why_and_before_tags_parses_all_clauses() {
    // Arrange.
    let source = r#"
source s from "*.s" {
  warn R forbid "a" message "m" why "w" fix "b" tags "style", "lint"
}
"#;

    // Act.
    let ast = parse_definition(source).unwrap();
    let rule = &ast.rules[0];

    // Assert.
    assert_eq!(rule.why.as_ref().map(|lit| lit.value.as_str()), Some("w"));
    assert!(rule.fix.is_some());
    assert_eq!(rule.tags, vec!["style", "lint"]);
}

#[test]
fn parse_definition_fix_after_tags_reports_error() {
    // Arrange.
    let source = r#"
source s from "*.s" {
  warn R forbid "a" message "m" tags "style" fix "b"
}
"#;

    // Act.
    let err = parse_definition(source).unwrap_err();

    // Assert.
    assert_eq!(err.message, "expected 'error', 'warn', or 'info', found 'fix'");
}

#[test]
fn parse_definition_file_test_expect_fix_parses_expected_snippet() {
    // Arrange.
    let source = r#"
source s from "*.s" { warn R forbid "a" message "m" fix "b" }
test "t" on s """a""" expect R at 1 fix """
  b
"""
"#;

    // Act.
    let parsed = super::parse_definition_file(source).unwrap();

    // Assert.
    assert_eq!(parsed.tests[0].expected_fix.as_deref(), Some("b"));
}

#[test]
fn parse_definition_file_test_expect_none_with_fix_reports_error() {
    // Arrange.
    let source = "source s from \"*.s\" {}\ntest \"t\" on s \"\"\"a\"\"\" expect none fix \"\"\"b\"\"\"";

    // Act.
    let err = super::parse_definition_file(source).unwrap_err();

    // Assert.
    assert_eq!(err.message, "'fix' cannot be combined with 'expect none'");
}
