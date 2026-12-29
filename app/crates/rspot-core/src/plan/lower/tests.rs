// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Unit tests for AST-to-IR lowering.
use super::lower_source;
use crate::{Interner, Severity, Span, TokenId, parse_definition};

const SAMPLE: &str = r#"
source txt from "**/*.txt" {
  warn NO_TODO
    forbid "TODO"
    message "Remove TODO."
}
"#;

#[test]
fn lower_source_interns_source_name() {
    // Arrange.
    let ast = parse_definition(SAMPLE).unwrap();
    let mut interner = Interner::new();

    // Act.
    let plan = lower_source(&ast, &mut interner).unwrap();

    // Assert.
    assert_eq!(interner.resolve(plan.name), "txt");
}

#[test]
fn lower_source_preserves_includes() {
    // Arrange.
    let ast = parse_definition(SAMPLE).unwrap();
    let mut interner = Interner::new();

    // Act.
    let plan = lower_source(&ast, &mut interner).unwrap();

    // Assert.
    assert_eq!(plan.includes, vec!["**/*.txt"]);
}

#[test]
fn lower_source_preserves_excludes() {
    // Arrange.
    let source = r#"source txt from "**/*.txt" excluding "**/gen/**" {}"#;
    let ast = parse_definition(source).unwrap();
    let mut interner = Interner::new();

    // Act.
    let plan = lower_source(&ast, &mut interner).unwrap();

    // Assert.
    assert_eq!(plan.excludes, vec!["**/gen/**"]);
}

#[test]
fn matches_path_included_file_returns_true() {
    // Arrange.
    let source = r#"source notes from "**/*.txt", "**/*.md" excluding "**/gen/**" {}"#;
    let ast = parse_definition(source).unwrap();
    let mut interner = Interner::new();
    let plan = lower_source(&ast, &mut interner).unwrap();

    // Act.
    let matched = plan.matches_path("docs/readme.md");

    // Assert.
    assert!(matched);
}

#[test]
fn matches_path_excluded_file_returns_false() {
    // Arrange.
    let source = r#"source notes from "**/*.txt" excluding "**/gen/**" {}"#;
    let ast = parse_definition(source).unwrap();
    let mut interner = Interner::new();
    let plan = lower_source(&ast, &mut interner).unwrap();

    // Act.
    let matched = plan.matches_path("src/gen/notes.txt");

    // Assert.
    assert!(!matched);
}

#[test]
fn matches_path_non_matching_file_returns_false() {
    // Arrange.
    let ast = parse_definition(SAMPLE).unwrap();
    let mut interner = Interner::new();
    let plan = lower_source(&ast, &mut interner).unwrap();

    // Act.
    let matched = plan.matches_path("src/main.rs");

    // Assert.
    assert!(!matched);
}

#[test]
fn lower_source_registers_literal_token_with_id_zero() {
    // Arrange.
    let ast = parse_definition(SAMPLE).unwrap();
    let mut interner = Interner::new();

    // Act.
    let plan = lower_source(&ast, &mut interner).unwrap();

    // Assert.
    assert_eq!(plan.tokens[0].id, TokenId(0));
}

#[test]
fn lower_source_interns_rule_id_and_metadata() {
    // Arrange.
    let ast = parse_definition(SAMPLE).unwrap();
    let mut interner = Interner::new();

    // Act.
    let plan = lower_source(&ast, &mut interner).unwrap();

    // Assert.
    let rule = &plan.rules[0];

    assert_eq!(
        (
            interner.resolve(rule.id),
            rule.severity,
            rule.steps.as_slice(),
            rule.message.parts()
        ),
        (
            "NO_TODO",
            Severity::Warn,
            [crate::RuleStep::Token(TokenId(0))].as_slice(),
            [crate::TemplatePart::Literal("Remove TODO.".to_string())].as_slice()
        )
    );
}

#[test]
fn lower_source_preserves_rule_excludes() {
    // Arrange.
    let source = r#"source txt from "**/*.txt" { warn NO_TODO forbid "TODO" excluding "**/gen/**" message "m" }"#;
    let ast = parse_definition(source).unwrap();
    let mut interner = Interner::new();

    // Act.
    let plan = lower_source(&ast, &mut interner).unwrap();

    // Assert.
    assert_eq!(plan.rules[0].excludes, vec!["**/gen/**"]);
}

#[test]
fn lower_source_preserves_comments() {
    // Arrange.
    let source = r#"source cs from "**/*.cs" { ignore comments "//", "/*".."*/" }"#;
    let ast = parse_definition(source).unwrap();
    let mut interner = Interner::new();

    // Act.
    let plan = lower_source(&ast, &mut interner).unwrap();

    // Assert.
    assert_eq!(plan.comments.len(), 2);
}

#[test]
fn lower_source_empty_comment_marker_returns_error() {
    // Arrange.
    let source = r#"source cs from "**/*.cs" { ignore comments "" }"#;
    let ast = parse_definition(source).unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.message, "comment marker must not be empty");
}

#[test]
fn lower_source_sets_verbatim_string_escape_to_doubled_end() {
    // Arrange.
    let source = r#"source cs from "**/*.cs" { ignore strings "@\"".."\"" }"#;
    let ast = parse_definition(source).unwrap();
    let mut interner = Interner::new();

    // Act.
    let plan = lower_source(&ast, &mut interner).unwrap();

    // Assert.
    assert_eq!(plan.strings[0].escape, crate::StringEscape::DoubledEnd);
}

#[test]
fn lower_source_sets_backtick_string_escape_to_none() {
    // Arrange.
    let source = r#"source go from "**/*.go" { ignore strings "`" }"#;
    let ast = parse_definition(source).unwrap();
    let mut interner = Interner::new();

    // Act.
    let plan = lower_source(&ast, &mut interner).unwrap();

    // Assert.
    assert_eq!(plan.strings[0].escape, crate::StringEscape::None);
}

#[test]
fn lower_source_empty_string_delimiter_returns_error() {
    // Arrange.
    let source = r#"source cs from "**/*.cs" { ignore strings "" }"#;
    let ast = parse_definition(source).unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.message, "string delimiter must not be empty");
}

#[test]
fn lower_source_derives_interpolation_closing_delimiters() {
    // Arrange.
    let source = r#"source js from "**/*.js" { ignore strings "`" except "`".."${" }"#;
    let ast = parse_definition(source).unwrap();
    let mut interner = Interner::new();

    // Act.
    let plan = lower_source(&ast, &mut interner).unwrap();

    // Assert.
    let interp = &plan.interpolations[0];

    assert_eq!((interp.end.as_str(), interp.expr_close), ("`", '}'));
}

#[test]
fn lower_source_unsupported_interpolation_delimiter_returns_error() {
    // Arrange.
    let source = r#"source cs from "**/*.cs" { ignore strings "\"" except "$\"".."<" }"#;
    let ast = parse_definition(source).unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(
        err.message,
        "unsupported interpolation delimiter '<'; expected '{', '(', or '['"
    );
}

#[test]
fn lower_source_duplicate_literal_reuses_token_id() {
    // Arrange.
    let source = r#"
source txt from "*.txt" {
  warn FIRST  forbid "TODO" message "First."
  error SECOND forbid "TODO" message "Second."
}
"#;
    let ast = parse_definition(source).unwrap();
    let mut interner = Interner::new();

    // Act.
    let plan = lower_source(&ast, &mut interner).unwrap();

    // Assert.
    assert_eq!(plan.tokens.len(), 1);
}

#[test]
fn lower_source_builtin_token_registers_builtin_pattern() {
    // Arrange.
    let source = r#"source x from "*.x" { warn R forbid ident message "m" }"#;
    let ast = parse_definition(source).unwrap();
    let mut interner = Interner::new();

    // Act.
    let plan = lower_source(&ast, &mut interner).unwrap();

    // Assert.
    assert_eq!(plan.tokens[0].pattern, crate::TokenPattern::Ident);
}

#[test]
fn lower_source_unknown_custom_token_returns_error() {
    // Arrange.
    let source = r#"source x from "*.x" { warn R forbid missing message "m" }"#;
    let ast = parse_definition(source).unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.message, "unknown token or pattern 'missing'");
}

#[test]
fn lower_source_reversed_char_range_returns_error() {
    // Arrange.
    let source = r#"source x from "*.x" { token bad = 'z'..'a' }"#;
    let ast = parse_definition(source).unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.message, "character range 'z'..'a' is reversed");
}

#[test]
fn lower_source_unknown_where_capture_returns_error() {
    // Arrange.
    let source = r#"source x from "*.x" { warn R forbid a:int where missing > 1 message "m" }"#;
    let ast = parse_definition(source).unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.message, "unknown capture 'missing' in where clause");
}

#[test]
fn lower_source_unknown_message_placeholder_returns_error() {
    // Arrange.
    let source = r#"source x from "*.x" { warn R forbid target:ident message "Bad '{missing}'." }"#;
    let ast = parse_definition(source).unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.message, "unknown placeholder '{missing}' in message template");
}

#[test]
fn lower_source_unknown_why_placeholder_returns_error() {
    // Arrange.
    let source = r#"source x from "*.x" { warn R forbid target:ident message "ok" why "See '{nope}'." }"#;
    let ast = parse_definition(source).unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.message, "unknown placeholder '{nope}' in message template");
}

#[test]
fn lower_source_partial_alternation_capture_returns_error() {
    // Arrange.
    let source = r#"source x from "*.x" { warn R forbid (verb:"get" | "post") message "m" }"#;
    let ast = parse_definition(source).unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.message, "capture 'verb' is not bound on every alternation branch");
}

#[test]
fn lower_source_optional_capture_returns_error() {
    // Arrange.
    let source = r#"source x from "*.x" { warn R forbid (name:ident)? "x" message "m" }"#;
    let ast = parse_definition(source).unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(
        err.message,
        "capture 'name' inside an optional group is not guaranteed to match"
    );
}

#[test]
fn lower_source_all_branches_binding_same_capture_succeeds() {
    // Arrange.
    let source = r#"source x from "*.x" { warn R forbid (verb:"get" | verb:"post") message "m" }"#;
    let ast = parse_definition(source).unwrap();
    let mut interner = Interner::new();

    // Act.
    let plan = lower_source(&ast, &mut interner).unwrap();

    // Assert.
    assert_eq!(plan.rules[0].captures, vec!["verb"]);
}

#[test]
fn lower_source_duplicate_pattern_returns_error() {
    // Arrange.
    let source = r#"source x from "*.x" { pattern p = "a" pattern p = "b" }"#;
    let ast = parse_definition(source).unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.message, "duplicate pattern 'p'");
}

#[test]
fn lower_source_leading_ellipsis_returns_error() {
    // Arrange.
    let source = r#"source x from "*.x" { warn R forbid ... ")" message "m" }"#;
    let ast = parse_definition(source).unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.message, "'...' cannot start a pattern");
}

#[test]
fn lower_source_trailing_ellipsis_returns_error() {
    // Arrange.
    let source = r#"source x from "*.x" { warn R forbid "(" ... message "m" }"#;
    let ast = parse_definition(source).unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.message, "'...' must be followed by an anchor token");
}

#[test]
fn lower_source_empty_literal_returns_error_with_span() {
    // Arrange.
    let source = r#"source txt from "*.txt" { warn R forbid "" message "m" }"#;
    let ast = parse_definition(source).unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.span, Span::new(40, 42));
}

#[test]
fn lower_source_overlapping_custom_tokens_returns_error() {
    // Arrange.
    let ast = parse_definition(
        r#"
source cs from "*.cs" {
  token word = ('a'..'z')+
  token tag  = 'a' ('a'..'z')*
  warn R1 forbid word message "w"
  warn R2 forbid tag  message "t"
}
"#,
    )
    .unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert!(err.message.contains("overlap at starting character 'a'"));
}

#[test]
fn lower_source_custom_token_swallowing_symbol_literal_returns_error() {
    // Arrange.
    let ast = parse_definition(
        r#"
source cs from "*.cs" {
  token pair = ('a'..'z')+ ':' ('a'..'z')+
  warn R1 forbid pair message "p"
  warn R2 forbid "foo" ":" "bar" message "c"
}
"#,
    )
    .unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert!(err.message.contains("can match symbol literal ':'"));
}

#[test]
fn lower_source_report_of_unknown_capture_returns_error() {
    // Arrange.
    let ast = parse_definition(r#"source x from "*.x" { warn R forbid "a" v:ident report w message "m" }"#).unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.message, "unknown capture 'w' in 'report'");
}

#[test]
fn lower_source_report_with_nested_match_returns_error() {
    // Arrange.
    let ast =
        parse_definition(r#"source x from "*.x" { warn R forbid "a" v:parens match ("b") report v message "m" }"#)
            .unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.message, "'report' cannot be combined with a nested 'match'");
}

#[test]
fn lower_source_count_unknown_capture_returns_error() {
    // Arrange.
    let ast = parse_definition(r#"source x from "*.x" { warn R forbid a:braces where count(b, "x") > 0 message "m" }"#)
        .unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.message, "unknown capture 'b' in where clause");
}

#[test]
fn lower_source_group_count_outside_group_rule_returns_error() {
    // Arrange.
    let ast =
        parse_definition(r#"source x from "*.x" { warn R forbid a:braces where count() > 0 message "m" }"#).unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.message, "group 'count(...)' can only be used in a 'group' rule");
}

#[test]
fn lower_source_count_recursive_pattern_stores_local_pattern_table() {
    // Arrange.
    let ast = parse_definition(
        r#"
source x from "*.x" {
  pattern unused = "u"
  pattern p = "(" p ")" | "a"
  warn R forbid body:braces where count(body, p) > 0 message "m"
}
"#,
    )
    .unwrap();
    let mut interner = Interner::new();

    // Act.
    let plan = lower_source(&ast, &mut interner).unwrap();
    let Some(crate::WhereExpr::Compare { left, .. }) = &plan.rules[0].filter else {
        panic!("expected comparison filter");
    };
    let crate::WhereExpr::Count {
        steps,
        tokens,
        patterns,
        ..
    } = left.as_ref()
    else {
        panic!("expected count expression");
    };

    // Assert.
    assert!(matches!(steps.as_slice(), [crate::RuleStep::Pattern(0)]) && patterns.len() == 1 && tokens.len() == 3);
}

#[test]
fn lower_source_contains_named_pattern_stores_local_pattern_table() {
    // Arrange.
    let ast = parse_definition(
        r#"
source x from "*.x" {
  pattern unused = "u"
  pattern flat = "<" ident ">"
  warn R forbid all:parens where all contains (flat) message "m"
}
"#,
    )
    .unwrap();
    let mut interner = Interner::new();

    // Act.
    let plan = lower_source(&ast, &mut interner).unwrap();
    let Some(crate::WhereExpr::Contains {
        steps,
        tokens,
        patterns,
        ..
    }) = &plan.rules[0].filter
    else {
        panic!("expected contains expression");
    };

    // Assert.
    assert!(matches!(steps.as_slice(), [crate::RuleStep::Pattern(0)]) && patterns.len() == 1 && tokens.len() == 3);
}

#[test]
fn lower_source_forbid_inner_match_named_pattern_stores_local_pattern_table() {
    // Arrange.
    let ast = parse_definition(
        r#"
source x from "*.x" {
  pattern unused = "u"
  pattern p = "(" p ")" | "a"
  warn R forbid braces match (p) message "m"
}
"#,
    )
    .unwrap();
    let mut interner = Interner::new();

    // Act.
    let plan = lower_source(&ast, &mut interner).unwrap();
    let inner = plan.rules[0].inner_match.as_ref().expect("expected inner match");

    // Assert.
    assert!(
        matches!(inner.steps.as_slice(), [crate::RuleStep::Pattern(0)])
            && inner.patterns.len() == 1
            && inner.tokens.len() == 3
    );
}

#[test]
fn lower_source_lookahead_and_lookbehind_produce_assertion_steps() {
    // Arrange.
    let ast = parse_definition(
        r#"source x from "*.x" { warn R forbid not preceded by "a" "b" followed by "c" message "m" }"#,
    )
    .unwrap();
    let mut interner = Interner::new();

    // Act.
    let plan = lower_source(&ast, &mut interner).unwrap();
    let steps = &plan.rules[0].steps;

    // Assert.
    assert!(
        matches!(steps[0], crate::RuleStep::Lookbehind { negated: true, .. })
            && matches!(steps[1], crate::RuleStep::Token(_))
            && matches!(steps[2], crate::RuleStep::Lookahead { negated: false, .. })
    );
}

#[test]
fn lower_source_capture_inside_lookahead_returns_error() {
    // Arrange.
    let ast =
        parse_definition(r#"source x from "*.x" { warn R forbid "a" not followed by x:ident message "m" }"#).unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(
        err.message,
        "capture 'x' is not allowed inside a lookahead/lookbehind assertion"
    );
}

#[test]
fn lower_source_capture_inside_lookbehind_returns_error() {
    // Arrange.
    let ast =
        parse_definition(r#"source x from "*.x" { warn R forbid preceded by prev:ident "b" message "m" }"#).unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(
        err.message,
        "capture 'prev' is not allowed inside a lookahead/lookbehind assertion"
    );
}

#[test]
fn lower_source_count_expands_named_pattern_inside_lookahead() {
    // Arrange.
    let ast = parse_definition(
        r#"
source x from "*.x" {
  pattern guard = "if"
  warn R forbid body:braces where count(body, "allow" not followed by guard) > 0 message "m"
}
"#,
    )
    .unwrap();
    let mut interner = Interner::new();

    // Act.
    let plan = lower_source(&ast, &mut interner).unwrap();

    // Assert.
    assert!(matches!(plan.rules[0].filter, Some(crate::WhereExpr::Compare { .. })));
}

#[test]
fn lower_source_quantify_empty_separator_returns_error() {
    // Arrange.
    let ast = parse_definition(
        r#"source x from "*.x" { warn R forbid body:braces where all s in body by "" (s != "") message "m" }"#,
    )
    .unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.message, "separator must not be empty");
}

#[test]
fn lower_source_quantify_unknown_target_returns_error() {
    // Arrange.
    let ast = parse_definition(
        r#"source x from "*.x" { warn R forbid body:braces where all s in missing by ";" (s != "") message "m" }"#,
    )
    .unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.message, "unknown capture 'missing' in where clause");
}

#[test]
fn lower_source_item_empty_separator_returns_error() {
    // Arrange.
    let ast = parse_definition(
        r#"source x from "*.x" { warn R forbid body:braces where item(body, "", 0) == "a" message "m" }"#,
    )
    .unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.message, "separator must not be empty");
}

#[test]
fn lower_source_item_count_unknown_target_returns_error() {
    // Arrange.
    let ast = parse_definition(
        r#"source x from "*.x" { warn R forbid body:braces where item_count(missing, ";") > 0 message "m" }"#,
    )
    .unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.message, "unknown capture 'missing' in where clause");
}

#[test]
fn lower_source_quantify_rejects_unbound_var_outside_predicate() {
    // Arrange.
    let ast = parse_definition(
        r#"
source x from "*.x" {
  warn R
    forbid body:braces
    where all s in body by ";" (s != "") && s == "a"
    message "m"
}
"#,
    )
    .unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.message, "unknown capture 's' in where clause");
}

#[test]
fn reject_span_ordering_in_derive_reports_alias_and_plain_span_with_exact_location() {
    // Arrange.
    let def = r#"
source S from "**/*.s" {
  fact A match "a" id:ident
  fact B match "b" id:ident
}

derive Pair.Bad from S.A
  join S.B as r on (file.path)
  where r.span > span
"#;
    let parsed = crate::parse_definition_file(def).unwrap();
    let mut interner = Interner::new();
    let plans: Vec<_> = parsed
        .all_sources()
        .map(|src| lower_source(src, &mut interner).unwrap())
        .collect();

    // Act.
    let err = crate::lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap_err();

    // Assert.
    assert_eq!(err.span.slice(def), "r.span");
    assert!(err.message.contains("start") && err.message.contains("end"));
}

#[test]
fn reject_span_ordering_for_plain_span_on_right_side_of_derive() {
    // Arrange.
    let def = r#"
source S from "**/*.s" {
  fact A match "a" id:ident
  fact B match "b" id:ident
}

derive Pair.Bad from S.A
  join S.B as r on (file.path)
  where "0..1" < span
"#;
    let parsed = crate::parse_definition_file(def).unwrap();
    let mut interner = Interner::new();
    let plans: Vec<_> = parsed
        .all_sources()
        .map(|src| lower_source(src, &mut interner).unwrap())
        .collect();

    // Act.
    let err = crate::lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap_err();

    // Assert.
    assert_eq!(err.span.slice(def), "span");
    assert!(err.message.contains("start") && err.message.contains("end"));
}

#[test]
fn reject_span_ordering_for_loop_variable_in_source_and_top_level_for_each() {
    // Arrange.
    let source_def = r#"
source S from "**/*.s" {
  fact A match "a" id:ident
  info BAD for each f in A where f.span >= "1..2" message "{f.id}"
}
"#;
    let top_def = r#"
source S from "**/*.s" {
  fact A match "a" id:ident
}

info BAD for each f in S.A where f.span <= "1..2" message "{f.id}"
"#;
    let mut interner = Interner::new();
    let ast = parse_definition(source_def).unwrap();
    let parsed = crate::parse_definition_file(top_def).unwrap();
    let plans: Vec<_> = parsed
        .all_sources()
        .map(|src| lower_source(src, &mut interner).unwrap())
        .collect();

    // Act.
    let source_err = lower_source(&ast, &mut interner).unwrap_err();
    let top_err = crate::lower_query_rules(&parsed.query_rules, &plans, &[], &mut interner).unwrap_err();

    // Assert.
    assert_eq!(source_err.span.slice(source_def), "f.span");
    assert_eq!(top_err.span.slice(top_def), "f.span");
    assert!(top_err.message.contains("start") && top_err.message.contains("end"));
}

#[test]
fn reject_span_ordering_for_parent_span_in_unless_condition() {
    // Arrange.
    let def = r#"
source S from "**/*.s" {
  fact A match "a" id:ident
  fact B match "b" id:ident
}

error BAD
  forbid S.A within S.B
  unless parent.span > "0..1"
  message "{id}"
"#;
    let parsed = crate::parse_definition_file(def).unwrap();
    let mut interner = Interner::new();
    let plans: Vec<_> = parsed
        .all_sources()
        .map(|src| lower_source(src, &mut interner).unwrap())
        .collect();

    // Act.
    let err = crate::lower_join_rules_with_derived(&parsed.join_rules, &plans, &[], &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.span.slice(def), "parent.span");
    assert!(err.message.contains("start") && err.message.contains("end"));
}

#[test]
fn reject_span_ordering_allows_equality_join_keys_lookup_and_capture_named_span() {
    // Arrange.
    let def = r#"
source S from "**/*.s" {
  fact A match "a" id:ident {
    peer_span = lookup(matching S.B on (id), span)
  }
  fact B match "b" id:ident
  fact Own match "o" span:int {
    wide = span > 5
  }
  warn FORBID_SPAN
    forbid "x" span:int
    where span > 5
    message "{span}"
  info OWN_LOOP
    for each o in Own
    where o.span > 5
    message "{o.span}"
}

derive Pair.Same from S.A
  join S.B as r on (span)
  where r.span == span && r.span != "0..0"

info MSG
  for each p in Pair.Same
  where p.span == "0..1"
  message "{p.span}:{p.peer_span}"
"#;
    let parsed = crate::parse_definition_file(def).unwrap();
    let mut interner = Interner::new();

    // Act.
    let plans: Vec<_> = parsed
        .all_sources()
        .map(|src| lower_source(src, &mut interner).unwrap())
        .collect();
    let derives = crate::lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
    let queries = crate::lower_query_rules(&parsed.query_rules, &plans, &derives, &mut interner).unwrap();

    // Assert.
    assert_eq!((plans.len(), derives.len(), queries.len()), (1, 1, 1));
}

#[test]
fn lower_source_with_defines_expands_calls_in_computed_where_and_unless() {
    // Arrange.
    let def = r#"
define component_name(text) = text.lower().replace(".", "_")
define is_public(name) = name.startsWith("pub_")
define is_high(n) = n > 1

source S from "**/*.s" {
  fact Component per file {
    component = component_name(file.dir.last("/"))
  }
  fact Item match name:ident
  warn R1 forbid id:ident where is_public(id) message "m"
}

warn J require S.Item matching S.Component on (file.dir)
  unless is_public(name)
  message "m"

warn G group S.Item by (file.dir) where is_high(count()) message "m"
"#;
    let parsed = crate::parse_definition_file(def).unwrap();
    let defines = crate::DefineEnv::compile(&parsed.defines).unwrap();
    let mut interner = Interner::new();

    // Act.
    let plan = super::lower_source_with_defines(parsed.source.as_ref().unwrap(), &defines, &mut interner).unwrap();
    let joins = super::lower_join_rules_with_defines(
        &parsed.join_rules,
        std::slice::from_ref(&plan),
        &[],
        &defines,
        &mut interner,
    )
    .unwrap();
    let groups =
        crate::lower_group_rules_with_defines(&parsed.group_rules, &[plan], &[], &defines, &mut interner).unwrap();

    // Assert.
    assert_eq!(joins.len(), 1);
    assert_eq!(groups.len(), 1);
}

#[test]
fn lower_source_with_defines_detects_deferred_computed_field_from_arg() {
    // Arrange.
    let def = r#"
define clean(text) = text.trim()

source S from "**/*.s" {
  fact Ref match k:ident
  fact Item match k:ident {
    peer = clean(lookup(matching S.Ref on (k), k))
  }
}
"#;
    let parsed = crate::parse_definition_file(def).unwrap();
    let defines = crate::DefineEnv::compile(&parsed.defines).unwrap();
    let mut interner = Interner::new();

    // Act.
    let plan = super::lower_source_with_defines(parsed.source.as_ref().unwrap(), &defines, &mut interner).unwrap();

    // Assert.
    assert!(plan.facts[1].computed.is_empty());
    assert_eq!(plan.facts[1].deferred_computed[0].name, "peer");
}

#[test]
fn lower_source_with_defines_argument_error_points_to_call_site() {
    // Arrange.
    let def = r#"
define clean(text) = text.lower()
source S from "**/*.s" {
  fact Item per file {
    out = clean(missing_field)
  }
}
"#;
    let parsed = crate::parse_definition_file(def).unwrap();
    let defines = crate::DefineEnv::compile(&parsed.defines).unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = super::lower_source_with_defines(parsed.source.as_ref().unwrap(), &defines, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.message, "unknown capture 'missing_field' in where clause");
    assert_eq!(err.span.slice(def), "missing_field");
}

#[test]
fn lower_source_with_defines_evaluates_expanded_computed_field() {
    // Arrange.
    let def = r#"
define component_name(text) = text.lower().replace(".", "_")
source S from "**/*.s" {
  fact Component per file {
    component = component_name(file.dir.last("/"))
  }
}
"#;
    let parsed = crate::parse_definition_file(def).unwrap();
    let defines = crate::DefineEnv::compile(&parsed.defines).unwrap();
    let mut interner = Interner::new();
    let plan = super::lower_source_with_defines(parsed.source.as_ref().unwrap(), &defines, &mut interner).unwrap();
    let mut table = crate::SourceTable::new();
    let id = table.add("services/Billing.Api/app.s", "ok");

    // Act.
    let facts = crate::extract_facts(&plan, table.get(id)).unwrap();

    // Assert.
    assert_eq!(
        facts[0].field("component"),
        Some(&crate::Value::Str("billing_api".to_string()))
    );
}

#[test]
fn lower_source_fix_replace_compiles_template_and_display_text() {
    // Arrange.
    let def = r#"
source s from "*.s" {
  warn R forbid verb:ident message "m" fix verb with "{verb.lower()}"
}
"#;
    let ast = parse_definition(def).unwrap();
    let mut interner = Interner::new();

    // Act.
    let plan = lower_source(&ast, &mut interner).unwrap();
    let fix = plan.rules[0].fix.as_ref().unwrap();

    // Assert.
    assert_eq!(fix.display_text(), r#"verb with "{verb.lower()}""#);
}

#[test]
fn lower_source_fix_after_newline_escapes_display_text() {
    // Arrange.
    let def = r#"
source s from "*.s" {
  info R forbid nl:newline message "m" fix after nl "\n"
}
"#;
    let ast = parse_definition(def).unwrap();
    let mut interner = Interner::new();

    // Act.
    let plan = lower_source(&ast, &mut interner).unwrap();
    let fix = plan.rules[0].fix.as_ref().unwrap();

    // Assert.
    assert_eq!(fix.display_text(), r#"after nl "\n""#);
}

#[test]
fn lower_source_fix_unknown_target_capture_reports_error() {
    // Arrange.
    let def = r#"
source s from "*.s" {
  warn R forbid "a" message "m" fix missing with "b"
}
"#;
    let ast = parse_definition(def).unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.message, "unknown capture 'missing' in 'fix'");
    assert_eq!(err.span.slice(def), "missing");
}

#[test]
fn lower_source_fix_unknown_template_placeholder_reports_error() {
    // Arrange.
    let def = r#"
source s from "*.s" {
  warn R forbid "a" message "m" fix "{missing}"
}
"#;
    let ast = parse_definition(def).unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.message, "unknown placeholder '{missing}' in message template");
}

#[test]
fn lower_source_fix_non_guaranteed_capture_reports_error() {
    // Arrange.
    let def = r#"
source s from "*.s" {
  warn R forbid (a:"a" | "b") message "m" fix a with "c"
}
"#;
    let ast = parse_definition(def).unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(&ast, &mut interner).unwrap_err();

    // Assert.
    assert!(err.message.contains("every branch") || err.message.contains("capture 'a'"));
}

#[test]
fn lower_source_fix_delete_without_target_lowers_cleanly() {
    // Arrange.
    let def = r#"
source s from "*.s" {
  warn R forbid ";" message "m" fix delete
}
"#;
    let ast = parse_definition(def).unwrap();
    let mut interner = Interner::new();

    // Act.
    let plan = lower_source(&ast, &mut interner).unwrap();
    let fix = plan.rules[0].fix.as_ref().unwrap();

    // Assert.
    assert_eq!(fix.target, None);
    assert_eq!(fix.action, crate::FixAction::Delete);
    assert_eq!(fix.display_text(), "delete");
}
