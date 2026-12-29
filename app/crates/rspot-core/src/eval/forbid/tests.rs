// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Unit tests for `forbid` rule matching and evaluation.
use super::{evaluate_forbid, evaluate_source};
use crate::{
    ForbidRule, Interner, LineCol, RuleStep, Severity, SourceTable, Span, Token, TokenId, TokenStream, lex_literal,
    lower_source, parse_definition,
};

fn make_rule(token_ids: Vec<TokenId>) -> ForbidRule {
    let mut interner = Interner::new();
    let id = interner.intern("NO_TODO");

    ForbidRule {
        id,
        severity: Severity::Warn,
        steps: token_ids.into_iter().map(RuleStep::Token).collect(),
        inner_match: None,
        captures: Vec::new(),
        filter: None,
        excludes: Vec::new(),
        report: None,
        message: crate::MessageTemplate::literal("Remove TODO."),
        why: None,
        fix: None,
        tags: Vec::new(),
    }
}

fn plan_for(definition: &str) -> crate::SourcePlan {
    let ast = parse_definition(definition).unwrap();
    let mut interner = Interner::new();

    lower_source(&ast, &mut interner).unwrap()
}

#[test]
fn evaluate_forbid_no_matching_tokens_returns_empty() {
    // Arrange.
    let rule = make_rule(vec![TokenId(0)]);
    let mut sources = SourceTable::new();
    let id = sources.add("a.txt", "x");
    let mut stream = TokenStream::new();

    stream.push_token(Token::new(TokenId(1), Span::new(0, 1)));

    // Act.
    let diagnostics = evaluate_forbid(&rule, sources.get(id), &stream).unwrap();

    // Assert.
    assert!(diagnostics.is_empty());
}

#[test]
fn evaluate_forbid_multiple_hits_returns_all_diagnostics() {
    // Arrange.
    let rule = make_rule(vec![TokenId(0)]);
    let mut sources = SourceTable::new();
    let id = sources.add("a.txt", "TODO ok TODO");
    let stream = lex_literal("TODO ok TODO", TokenId(0), "TODO");

    // Act.
    let diagnostics = evaluate_forbid(&rule, sources.get(id), &stream).unwrap();

    // Assert.
    let spans: Vec<Span> = diagnostics.iter().map(|diag| diag.location.unwrap().span).collect();

    assert_eq!(spans, vec![Span::new(0, 4), Span::new(8, 12)]);
}

#[test]
fn evaluate_forbid_invalid_where_predicate_returns_eval_error() {
    // Arrange.
    let plan = plan_for(
        r#"
source cs from "**/*.cs" {
  warn BAD_WHERE forbid "var" name:ident where name > 5 message "bad"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("app.cs", "var x");
    let stream = crate::lex_literals("var x", &plan.tokens);

    // Act.
    let result = evaluate_forbid(&plan.rules[0], sources.get(id), &stream);

    // Assert.
    let errors = result.unwrap_err();

    assert!(errors.len() == 1 && errors[0].file_path == "app.cs");
}

#[test]
fn evaluate_source_multiline_file_reports_exact_line_and_column() {
    // Arrange.
    let plan = plan_for(r#"source txt from "*.txt" { warn NO_TODO forbid "TODO" message "Remove TODO." }"#);
    let mut sources = SourceTable::new();
    let id = sources.add("notes.txt", "line 1\n  TODO");
    let file = sources.get(id);

    // Act.
    let diagnostics = evaluate_source(&plan, file).unwrap();

    // Assert.
    let pos = file.position(diagnostics[0].location.unwrap().span.start);

    assert_eq!(pos, LineCol { line: 2, column: 3 });
}

#[test]
fn evaluate_source_multiple_rules_orders_diagnostics_by_position() {
    // Arrange.
    let plan = plan_for(
        r#"
source txt from "*.txt" {
  warn NO_TODO  forbid "TODO"  message "Remove TODO."
  error NO_FIXME forbid "FIXME" message "Remove FIXME."
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("notes.txt", "FIXME then TODO");
    let file = sources.get(id);

    // Act.
    let diagnostics = evaluate_source(&plan, file).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["Remove FIXME.", "Remove TODO."]);
}

#[test]
fn evaluate_source_overlapping_literals_uses_longest_match() {
    // Arrange.
    let plan = plan_for(
        r#"
source txt from "*.txt" {
  warn SINGLE forbid "="  message "single"
  warn DOUBLE forbid "==" message "double"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("expr.txt", "a == b");
    let file = sources.get(id);

    // Act.
    let diagnostics = evaluate_source(&plan, file).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["double"]);
}

#[test]
fn evaluate_source_exact_sequence_spans_first_to_last_token() {
    // Arrange.
    let plan = plan_for(r#"source js from "*.js" { warn NO_LOG forbid "console" "." "log" message "Avoid." }"#);
    let mut sources = SourceTable::new();
    let id = sources.add("app.js", "console.log('hi')");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics[0].location.unwrap().span, Span::new(0, 11));
}

#[test]
fn evaluate_source_sequence_with_intervening_whitespace_matches() {
    // Arrange.
    let plan = plan_for(r#"source js from "*.js" { warn NO_LOG forbid "console" "." "log" message "Avoid." }"#);
    let mut sources = SourceTable::new();
    let id = sources.add("app.js", "console  .\n  log('hi')");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics[0].location.unwrap().span, Span::new(0, 16));
}

#[test]
fn evaluate_source_sequence_with_non_whitespace_gap_does_not_match() {
    // Arrange.
    let plan = plan_for(r#"source js from "*.js" { warn NO_LOG forbid "console" "." "log" message "Avoid." }"#);
    let mut sources = SourceTable::new();
    let id = sources.add("app.js", "console foo.log('hi')");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert!(diagnostics.is_empty());
}

#[test]
fn evaluate_source_partial_sequence_does_not_match() {
    // Arrange.
    let plan = plan_for(r#"source js from "*.js" { warn NO_LOG forbid "console" "." "log" message "Avoid." }"#);
    let mut sources = SourceTable::new();
    let id = sources.add("app.js", "console.info('hi')");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert!(diagnostics.is_empty());
}

#[test]
fn evaluate_source_rule_excluding_skips_only_matching_rule() {
    // Arrange.
    let plan = plan_for(
        r#"
source txt from "**/*.txt" {
  warn NO_TODO  forbid "TODO"  excluding "**/generated/**" message "todo"
  error NO_FIXME forbid "FIXME" message "fixme"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("src/generated/notes.txt", "TODO FIXME");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["fixme"]);
}

#[test]
fn evaluate_source_ignore_comments_skips_matches_inside_comments() {
    // Arrange.
    let plan = plan_for(
        r#"
source cs from "**/*.cs" {
  ignore comments "//", "/*".."*/"
  warn NO_TODO forbid "TODO" message "Remove TODO."
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("app.cs", "// TODO\n/* TODO */\nTODO");
    let file = sources.get(id);

    // Act.
    let diagnostics = evaluate_source(&plan, file).unwrap();

    // Assert.
    let pos = file.position(diagnostics[0].location.unwrap().span.start);

    assert_eq!((diagnostics.len(), pos), (1, LineCol { line: 3, column: 1 }));
}

#[test]
fn evaluate_source_ignore_strings_skips_matches_inside_literals() {
    // Arrange.
    let plan = plan_for(
        r#"
source cs from "**/*.cs" {
  ignore strings "\"", "@\"".."\""
  warn NO_TODO forbid "TODO" message "Remove TODO."
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("app.cs", "var a = \"TODO\";\nvar b = @\"TODO\";\nTODO");
    let file = sources.get(id);

    // Act.
    let diagnostics = evaluate_source(&plan, file).unwrap();

    // Assert.
    let pos = file.position(diagnostics[0].location.unwrap().span.start);

    assert_eq!((diagnostics.len(), pos), (1, LineCol { line: 3, column: 1 }));
}

#[test]
fn evaluate_source_ignore_strings_except_analyzes_interpolation_expr() {
    // Arrange.
    let plan = plan_for(
        r#"
source cs from "**/*.cs" {
  ignore strings "\"" except "$\"".."{"
  warn NO_DATETIME_NOW forbid "DateTime" "." "Now" message "Use UtcNow."
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("app.cs", "var a = \"DateTime.Now\";\nvar b = $\"{DateTime.Now}\";");
    let file = sources.get(id);

    // Act.
    let diagnostics = evaluate_source(&plan, file).unwrap();

    // Assert.
    let pos = file.position(diagnostics[0].location.unwrap().span.start);

    assert_eq!((diagnostics.len(), pos), (1, LineCol { line: 2, column: 12 }));
}

#[test]
fn evaluate_source_flat_skip_allows_trailing_comma_and_mixed_punctuation() {
    // Arrange.
    let plan = plan_for(r#"source x from "*.x" { warn R forbid "fn" "(" ... ")" message "call" }"#);
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "fn(a; b: [1, 2],)");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics[0].location.unwrap().span, Span::new(0, 17));
}

#[test]
fn evaluate_source_flat_skip_stops_at_first_anchor_without_nesting() {
    // Arrange.
    let plan = plan_for(r#"source x from "*.x" { warn R forbid "(" ... ")" message "group" }"#);
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "(a, (b))");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics[0].location.unwrap().span, Span::new(0, 7));
}

#[test]
fn evaluate_source_flat_skip_matches_empty_span_between_anchors() {
    // Arrange.
    let plan = plan_for(r#"source x from "*.x" { warn R forbid "(" ... ")" message "group" }"#);
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "call()");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics[0].location.unwrap().span, Span::new(4, 6));
}

#[test]
fn evaluate_source_flat_skip_ignores_anchor_inside_string() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  ignore strings "\""
  warn R forbid "(" ... ")" message "group"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "f(\")\", x)");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics[0].location.unwrap().span, Span::new(1, 9));
}

#[test]
fn evaluate_source_alternation_matches_second_branch_on_backtrack() {
    // Arrange.
    let plan = plan_for(r#"source x from "*.x" { warn R forbid ("a" | "a" "b") "c" message "m" }"#);
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "a b c");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics[0].location.unwrap().span, Span::new(0, 5));
}

#[test]
fn evaluate_source_optional_matches_when_present_and_absent() {
    // Arrange.
    let plan = plan_for(r#"source x from "*.x" { warn R forbid "async"? "fn" message "m" }"#);
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "async fn; fn");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let spans: Vec<Span> = diagnostics.iter().map(|diag| diag.location.unwrap().span).collect();

    assert_eq!(spans, vec![Span::new(0, 8), Span::new(10, 12)]);
}

#[test]
fn evaluate_source_zero_or_more_matches_repeated_dotted_segments() {
    // Arrange.
    let plan = plan_for(r#"source x from "*.x" { warn R forbid ident ("." ident)* message "m" }"#);
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "a.b.c");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics[0].location.unwrap().span, Span::new(0, 5));
}

#[test]
fn evaluate_source_one_or_more_backtracks_for_trailing_anchor() {
    // Arrange.
    let plan = plan_for(r#"source x from "*.x" { warn R forbid "a"+ "a" message "m" }"#);
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "a a a");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics[0].location.unwrap().span, Span::new(0, 5));
}

#[test]
fn evaluate_source_one_or_more_zero_progress_inner_terminates() {
    // Arrange.
    let plan = plan_for(r#"source x from "*.x" { warn R forbid ("a"?)+ "b" message "m" }"#);
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "b");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics[0].location.unwrap().span, Span::new(0, 1));
}

#[test]
fn evaluate_source_reused_pattern_matches_in_two_rules() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  pattern qual = ident ("." ident)*
  warn FIRST  forbid "call" qual message "first"
  error SECOND forbid "drop" qual message "second"
}
"#,
    );

    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "call a.b; drop c.d");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["first", "second"]);
}

#[test]
fn evaluate_source_recursive_balanced_pattern_matches_nested_parens() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  pattern group = "(" group* ")"
  warn R forbid group message "group"
}
"#,
    );

    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "( ( ) ( ) )");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics[0].location.unwrap().span, Span::new(0, 11));
}

#[test]
fn evaluate_source_left_recursive_pattern_terminates_safely() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  pattern a = b
  pattern b = a
  warn R forbid a message "loop"
}
"#,
    );

    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "x");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert!(diagnostics.is_empty());
}

#[test]
fn evaluate_source_for_each_rule_filters_and_interpolates_fact_fields() {
    // Arrange.
    let plan = plan_for(
        r#"
source cs from "**/*.cs" {
  ignore comments "//"
  ignore strings "\""
  fact Route match verb:("MapGet" | "MapPost") "(" route:str ")" chain:("." ident "(" str ")")* {
    clean_route = route.unquote()
    has_tag = chain contains ".tag("
  }

  warn ROUTE_MISSING_TAG
    for each r in Route
    where !r.has_tag
    message "Route '{r.clean_route}' in '{r.file.name}' is missing a tag."
    why "Add .tag(...) to {r.verb}."
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("api/Routes.cs", "MapGet(\"/ok\").tag(\"Ok\"); MapPost(\"/missing\")");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(
        (
            diagnostics.len(),
            diagnostics[0].message.as_str(),
            diagnostics[0].why.as_deref()
        ),
        (
            1,
            "Route '/missing' in 'Routes.cs' is missing a tag.",
            Some("Add .tag(...) to MapPost.")
        )
    );
}

#[test]
fn evaluate_source_nested_match_reports_inner_span_line_and_column() {
    // Arrange.
    let plan = plan_for(
        r#"
source cs from "**/*.cs" {
  ignore comments "//"
  ignore strings "\""
  warn EMPTY_REASON
    forbid "SuppressMessage" parens
    match ("reason" "=" text:str)
    where text.unquote().trim() == ""
    message "Empty reason."
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.cs", "SuppressMessage(\n  \"Rule\",\n  reason = \"   \"\n)");
    let file = sources.get(id);

    // Act.
    let diagnostics = evaluate_source(&plan, file).unwrap();

    // Assert.
    let pos = file.position(diagnostics[0].location.unwrap().span.start);

    assert_eq!(
        (
            diagnostics.len(),
            pos,
            diagnostics[0].location.unwrap().span.slice(file.text())
        ),
        (1, LineCol { line: 3, column: 3 }, "reason = \"   \"")
    );
}

#[test]
fn evaluate_source_nested_match_reports_multiple_inner_hits() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  ignore strings "\""
  warn EMPTY_OPTION
    forbid "options" braces
    match (key:ident "=" val:str)
    where val.unquote().trim() == ""
    message "Empty '{key}'."
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "options { first = \"\"; ok = \"yes\"; second = \"   \"; }");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["Empty 'first'.", "Empty 'second'."]);
}

#[test]
fn evaluate_source_does_not_contain_reports_when_subpattern_absent() {
    // Arrange.
    let plan = plan_for(
        r#"
source cs from "**/*.cs" {
  ignore comments "//"
  ignore strings "\""
  warn R
    forbid "SuppressMessage" args:parens
    where args does not contain ("reason" "=" str)
    message "Missing reason."
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.cs", r#"SuppressMessage("A", "B")"#);

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics.len(), 1);
}

#[test]
fn evaluate_source_does_not_contain_ignores_when_subpattern_present() {
    // Arrange.
    let plan = plan_for(
        r#"
source cs from "**/*.cs" {
  ignore strings "\""
  warn R
    forbid "SuppressMessage" args:parens
    where args does not contain ("reason" "=" str)
    message "Missing reason."
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.cs", r#"SuppressMessage("A", reason = "Needed.")"#);

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert!(diagnostics.is_empty());
}

#[test]
fn evaluate_source_contains_finds_nested_subpattern_and_ignores_comments() {
    // Arrange.
    let plan = plan_for(
        r#"
source cs from "**/*.cs" {
  ignore comments "//"
  ignore strings "\""
  warn R
    forbid "Call" args:parens
    where args contains ("flag" "=" str)
    message "Found flag."
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.cs", "Call(// flag = \"no\"\n1)\nCall(inner(flag = \"yes\"))");
    let file = sources.get(id);

    // Act.
    let diagnostics = evaluate_source(&plan, file).unwrap();

    // Assert.
    let pos = file.position(diagnostics[0].location.unwrap().span.start);

    assert_eq!((diagnostics.len(), pos), (1, LineCol { line: 3, column: 1 }));
}

#[test]
fn evaluate_source_where_unquote_trim_and_lower_filter_quoted_strings() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid s:str
    where s.unquote().trim().lower() == "empty"
    message "Got '{s.unquote().trim().lower()}'."
}
"#,
    );

    let mut sources = SourceTable::new();
    let id = sources.add("a.x", r#""  EmPtY  " "other" """#);

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["Got 'empty'."]);
}

#[test]
fn evaluate_source_where_starts_with_and_ends_with_match_prefixes_and_suffixes() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid name:ident
    where name.startsWith("tests_") && name.endsWith("_ok")
    message "{name}"
}
"#,
    );

    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "tests_foo_ok test_foo_ok tests_foo_bad");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["tests_foo_ok"]);
}

#[test]
fn evaluate_source_where_compact_removes_whitespace_inside_capture() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:(ident ("." ident)*)
    where p.compact() == "input.request.path"
    message "hit"
}
"#,
    );

    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "input . request . path");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics.len(), 1);
}

#[test]
fn evaluate_source_where_first_returns_text_before_first_separator() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:(ident ("." ident)*)
    where p.first(".") == "input"
    message "{p.first(\".\")}"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "input.request.path");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["input"]);
}

#[test]
fn evaluate_source_where_last_returns_text_after_last_separator() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:(ident ("." ident)*)
    where p.last(".") == "path"
    message "{p.last(\".\")}"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "input.request.path");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["path"]);
}

#[test]
fn evaluate_source_where_last_without_separator_returns_whole_text() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:(ident ("." ident)*)
    where p.last(".") == "input"
    message "hit"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "input");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics.len(), 1);
}

#[test]
fn evaluate_source_where_parts_counts_separated_segments() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:(ident ("." ident)*)
    where p.parts(".") == 3
    message "{p.parts(\".\")}"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "input.request.path");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["3"]);
}

#[test]
fn evaluate_source_where_parts_without_separator_counts_one() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:(ident ("." ident)*)
    where p.parts(".") == 1
    message "hit"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "input");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics.len(), 1);
}

#[test]
fn evaluate_source_where_part_returns_segment_at_index() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:(ident ("." ident)*)
    where p.part(".", 1) == "request"
    message "{p.part(\".\", 1)}"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "input.request.path");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["request"]);
}

#[test]
fn evaluate_source_where_part_negative_index_counts_from_end() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:(ident ("." ident)*)
    where p.part(".", -1) == "path"
    message "hit"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "input.request.path");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics.len(), 1);
}

#[test]
fn evaluate_source_where_part_out_of_range_returns_empty_text() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:(ident ("." ident)*)
    where p.part(".", 5) == ""
    message "hit"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "input.request.path");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics.len(), 1);
}

#[test]
fn evaluate_source_where_part_negative_index_out_of_range_returns_empty_text() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:(ident ("." ident)*)
    where p.part(".", -9) == ""
    message "hit"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "input");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics.len(), 1);
}

#[test]
fn evaluate_source_where_part_with_text_index_reports_evaluation_error() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where p.part(".", "1") == "x"
    message "hit"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "input");

    // Act.
    let result = evaluate_source(&plan, sources.get(id));

    // Assert.
    assert!(result.is_err());
}

#[test]
fn evaluate_source_where_first_with_empty_separator_reports_evaluation_error() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:(ident ("." ident)*)
    where p.first("") == "x"
    message "hit"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "input");

    // Act.
    let result = evaluate_source(&plan, sources.get(id));

    // Assert.
    assert!(result.is_err());
}

#[test]
fn evaluate_source_where_unquote_leaves_empty_string_intact() {
    // Arrange.
    let plan = plan_for(r#"source x from "*.x" { warn R forbid s:str where s.unquote() == "" message "empty" }"#);
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", r#""" "a""#);

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics.len(), 1);
}

#[test]
fn evaluate_source_where_in_matches_listed_values() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where p in ("alpha", "gamma")
    message "{p}"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "alpha beta gamma");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["alpha", "gamma"]);
}

#[test]
fn evaluate_source_where_not_in_matches_unlisted_values() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where p not in ("alpha", "gamma")
    message "{p}"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "alpha beta gamma");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["beta"]);
}

#[test]
fn evaluate_source_where_in_single_item_list_matches_that_value() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where p in ("beta")
    message "{p}"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "alpha beta gamma");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["beta"]);
}

#[test]
fn evaluate_source_where_in_accepts_helper_result_as_value() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where p.first("_") in ("a", "c")
    message "{p}"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "a_1 b_2 c_3");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["a_1", "c_3"]);
}

#[test]
fn evaluate_source_where_in_compares_integers() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where p.parts("_") in (1, 3)
    message "{p}"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "a b_c d_e_f");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["a", "d_e_f"]);
}

#[test]
fn evaluate_source_where_in_combines_with_boolean_operators() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where p in ("a", "b") && p != "b"
    message "{p}"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "a b c");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["a"]);
}

#[test]
fn evaluate_source_where_negated_in_group_excludes_listed_values() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where !(p in ("a"))
    message "{p}"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "a b");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["b"]);
}

#[test]
fn evaluate_source_where_includes_matches_substring_anywhere() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:str
    where p.unquote().includes("api")
    message "{p}"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", r#""GET /api/x" "GET /web""#);

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["\"GET /api/x\""]);
}

#[test]
fn evaluate_source_where_length_counts_characters() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where p.length() > 3
    message "{p}"
}
"#,
    );

    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "ab abcd");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["abcd"]);
}

#[test]
fn evaluate_source_where_length_counts_unicode_characters_not_bytes() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:str
    where p.unquote().length() == 2
    message "{p}"
}
"#,
    );

    let mut sources = SourceTable::new();
    let id = sources.add("a.x", r#""éé" "abc""#);

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["\"éé\""]);
}

#[test]
fn evaluate_source_where_replace_substitutes_every_occurrence() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where p.replace("_", "-") == "a-b-c"
    message "{p}"
}
"#,
    );

    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "a_b_c a-b");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["a_b_c"]);
}

#[test]
fn evaluate_source_where_matches_star_spans_any_characters() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:str
    where p.unquote().matches("GET /api/*")
    message "{p}"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", r#""GET /api/a/b" "POST /api/a""#);

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["\"GET /api/a/b\""]);
}

#[test]
fn evaluate_source_where_matches_question_mark_spans_one_character() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where p.matches("a?c")
    message "{p}"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "abc ac abbc");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["abc"]);
}

#[test]
fn evaluate_source_where_matches_requires_whole_text_match() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where p.matches("ab")
    message "{p}"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "ab abc");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["ab"]);
}

#[test]
fn evaluate_source_where_replace_with_empty_search_reports_evaluation_error() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid p:ident
    where p.replace("", "x") == "y"
    message "hit"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "abc");

    // Act.
    let result = evaluate_source(&plan, sources.get(id));

    // Assert.
    assert!(result.is_err());
}

#[test]
fn evaluate_source_for_each_where_contains_searches_fact_field() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  fact Block match "block" name:ident body:braces
  warn R
    for each b in Block
    where b.body contains ("shared" "." ident)
    message "{b.name}"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "block a { shared.x } block b { other.x }");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["a"]);
}

#[test]
fn evaluate_source_for_each_where_does_not_contain_searches_fact_field() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  fact Block match "block" name:ident body:braces
  warn R
    for each b in Block
    where b.body does not contain ("shared" "." ident)
    message "{b.name}"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "block a { shared.x } block b { other.x }");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["b"]);
}

#[test]
fn evaluate_source_report_points_diagnostic_at_named_capture() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid "app" "." verb:ident
    report verb
    message "{verb}"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "app.Get");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics[0].location.unwrap().span, Span::new(4, 7));
}

#[test]
fn evaluate_source_without_report_points_diagnostic_at_whole_match() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid "app" "." verb:ident
    message "{verb}"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "app.Get");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics[0].location.unwrap().span, Span::new(0, 7));
}

#[test]
fn evaluate_source_report_after_where_filters_before_reporting() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid "app" "." verb:ident
    where verb == "Get"
    report verb
    message "{verb}"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "app.Get app.Post");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics.len(), 1);
}

#[test]
fn evaluate_source_where_comparison_filters_matches() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid "port" "=" p:int
    where p > 1024 && p <= 65535
    message "High port {p}."
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "port = 80; port = 8080; port = 70000");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["High port 8080."]);
}

#[test]
fn evaluate_source_where_not_operator_negates_comparison() {
    // Arrange.
    let plan = plan_for(r#"source x from "*.x" { warn R forbid name:ident where !(name == "ok") message "{name}" }"#);
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "ok bad");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["bad"]);
}

#[test]
fn evaluate_source_where_and_short_circuits_invalid_rhs() {
    // Arrange.
    let plan = plan_for(r#"source x from "*.x" { warn R forbid name:ident where false && name > 5 message "m" }"#);
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "abc");
    let file = sources.get(id);
    let report = super::parse_source(
        &plan_for(r#"source x from "*.x" { warn R forbid name:ident message "m" }"#),
        file,
    )
    .unwrap();

    // Act.
    let value = plan.rules[0]
        .filter
        .as_ref()
        .unwrap()
        .eval(&report.matches[0].captures, file.text());

    // Assert.
    assert_eq!(value, Ok(crate::Value::Bool(false)));
}

#[test]
fn evaluate_source_where_or_short_circuits_invalid_rhs() {
    // Arrange.
    let plan = plan_for(r#"source x from "*.x" { warn R forbid name:ident where true || name > 5 message "m" }"#);
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "abc");
    let file = sources.get(id);
    let report = super::parse_source(
        &plan_for(r#"source x from "*.x" { warn R forbid name:ident message "m" }"#),
        file,
    )
    .unwrap();

    // Act.
    let value = plan.rules[0]
        .filter
        .as_ref()
        .unwrap()
        .eval(&report.matches[0].captures, file.text());

    // Assert.
    assert_eq!(value, Ok(crate::Value::Bool(true)));
}

#[test]
fn evaluate_source_interpolates_message_and_why_with_escapes_and_brackets() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  warn R
    forbid target:ident "(" ... ")"
    message "Avoid '{target}' [deprecated] {{literal}}."
    why "Replace '{target}'."
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "alert(1)");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(
        (diagnostics[0].message.as_str(), diagnostics[0].why.as_deref()),
        ("Avoid 'alert' [deprecated] {literal}.", Some("Replace 'alert'."))
    );
}

#[test]
fn parse_source_named_capture_records_matched_span() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  pattern qual = ident ("." ident)*
  warn R forbid target:qual "(" ... ")" message "m"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "console.log(1)");
    let file = sources.get(id);

    // Act.
    let report = super::parse_source(&plan, file).unwrap();

    // Assert.
    let captured = report.matches[0].captures["target"].slice(file.text());

    assert_eq!(captured, "console.log");
}

#[test]
fn parse_source_alternation_capture_binds_winning_branch() {
    // Arrange.
    let plan = plan_for(r#"source x from "*.x" { warn R forbid (verb:"get" | verb:"post") message "m" }"#);
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "post");
    let file = sources.get(id);

    // Act.
    let report = super::parse_source(&plan, file).unwrap();

    // Assert.
    let captured = report.matches[0].captures["verb"].slice(file.text());

    assert_eq!(captured, "post");
}

#[test]
fn evaluate_source_rule_excluding_still_reports_on_non_excluded_file() {
    // Arrange.
    let plan = plan_for(
        r#"
source txt from "**/*.txt" {
  warn NO_TODO forbid "TODO" excluding "**/generated/**" message "todo"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("src/notes.txt", "TODO");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics.len(), 1);
}

#[test]
fn evaluate_source_adjacent_tokens_separated_by_block_comment_matches() {
    // Arrange.
    let plan = plan_for(
        r#"
source cs from "**/*.cs" {
  ignore comments "/*".."*/"
  warn NO_FOO forbid "foo" "(" ")" message "Avoid foo."
}
"#,
    );

    let mut sources = SourceTable::new();
    let id = sources.add("app.cs", "foo /* comment */ ()");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics.len(), 1);
}

#[test]
fn evaluate_source_adjacent_tokens_separated_by_line_comment_matches() {
    // Arrange.
    let plan = plan_for(
        r#"
source cs from "**/*.cs" {
  ignore comments "//"
  warn NO_FOO forbid "foo" "(" ")" message "Avoid foo."
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("app.cs", "foo // comment\n()");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics.len(), 1);
}

#[test]
fn evaluate_source_adjacent_tokens_separated_by_ignored_string_does_not_match() {
    // Arrange.
    let plan = plan_for(
        r#"
source cs from "**/*.cs" {
  ignore strings "\""
  warn NO_FOO forbid "foo" "(" ")" message "Avoid foo."
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("app.cs", "foo \"text\" ()");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert!(diagnostics.is_empty());
}

#[test]
fn evaluate_source_invalid_where_predicate_returns_eval_error() {
    // Arrange.
    let plan = plan_for(
        r#"
source cs from "**/*.cs" {
  warn BAD_WHERE forbid "var" name:ident where name > 5 message "bad"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("app.cs", "var x");

    // Act.
    let result = evaluate_source(&plan, sources.get(id));

    // Assert.
    let errors = result.unwrap_err();

    assert!(errors.len() == 1 && errors[0].file_path == "app.cs");
}

#[test]
fn evaluate_source_ident_matches_even_when_other_rule_uses_same_literal() {
    // Arrange.
    let plan = plan_for(
        r#"
source cs from "**/*.cs" {
  warn CALL_RULE forbid name:ident "(" ")" message "call:{name}"
  warn FOO_RULE  forbid "foo" message "foo"
}
"#,
    );

    let mut sources = SourceTable::new();
    let id = sources.add("app.cs", "foo()");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["call:foo", "foo"]);
}

#[test]
fn evaluate_source_literal_parens_matches_alongside_unrelated_parens_rule() {
    // Arrange.
    let plan = plan_for(
        r#"
source cs from "**/*.cs" {
  warn CALL_RULE  forbid name:ident "(" ")" message "call:{name}"
  warn OTHER_RULE forbid "bar" parens message "bar"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("app.cs", "foo() bar(1)");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["call:foo", "bar"]);
}

#[test]
fn evaluate_source_longer_custom_token_does_not_hide_literal_rule() {
    // Arrange.
    let plan = plan_for(
        r#"
source txt from "*.txt" {
  token slug = ('a'..'z')+ '-' ('a'..'z')+
  warn FOO_RULE  forbid "foo" message "foo"
  warn SLUG_RULE forbid slug  message "slug"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.txt", "foo-bar");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["foo", "slug"]);
}

#[test]
fn evaluate_source_custom_token_referenced_via_pattern_still_matches() {
    // Arrange.
    let plan = plan_for(
        r#"
source txt from "*.txt" {
  token slug = ('a'..'z')+ '-' ('a'..'z')+
  pattern slug_pat = slug
  warn FOO_RULE  forbid "foo"    message "foo"
  warn SLUG_RULE forbid slug_pat message "slug"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.txt", "foo-bar");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["foo", "slug"]);
}

#[test]
fn parse_source_longer_custom_token_does_not_hide_literal_rule() {
    // Arrange.
    let plan = plan_for(
        r#"
source txt from "*.txt" {
  token slug = ('a'..'z')+ '-' ('a'..'z')+
  warn FOO_RULE  forbid "foo" message "foo"
  warn SLUG_RULE forbid slug  message "slug"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.txt", "foo-bar");

    // Act.
    let report = super::parse_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let spans: Vec<Span> = report.matches.iter().map(|matched| matched.span).collect();

    assert_eq!(spans, vec![Span::new(0, 3), Span::new(0, 7)]);
}

#[test]
fn evaluate_source_newline_in_other_rule_does_not_break_multiline_match() {
    // Arrange.
    let plan = plan_for(
        r#"
source txt from "*.txt" {
  warn PAIR forbid "foo" "bar" message "pair"
  warn EOL  forbid "baz" newline message "eol"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.txt", "foo\nbar baz\n");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

    assert_eq!(messages, vec!["pair", "eol"]);
}

#[test]
fn evaluate_source_with_facts_returns_diagnostics_and_facts_together() {
    // Arrange.
    let plan = plan_for(
        r#"
source txt from "*.txt" {
  fact Item match name:ident
  warn NO_TODO forbid "TODO" message "todo"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.txt", "TODO ok");

    // Act.
    let eval = super::evaluate_source_with_facts(&plan, sources.get(id), true).unwrap();

    // Assert.
    assert_eq!((eval.diagnostics.len(), eval.facts.len()), (1, 2));
}

#[test]
fn evaluate_source_count_flags_allow_body_with_more_than_two_conditions() {
    // Arrange.
    let plan = plan_for(
        r##"
source Rego from "*.rego" {
  ignore comments "#"
  ignore strings "\""
  warn TOO_MANY
    forbid "allow" "if" body:braces
    where count(body, ident ("==" | "!=") (ident | str | int)) > 2
    message "too many conditions"
}
"##,
    );
    let mut sources = SourceTable::new();
    let id = sources.add(
        "a.rego",
        "allow if { a == 1; b == 2 }\nallow if { a == 1; b == \"x\"; c != d # e == 5\n}",
    );

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics.len(), 1);
}

#[test]
fn evaluate_source_count_ignores_comments_and_strings_inside_body() {
    // Arrange.
    let plan = plan_for(
        r##"
source Rego from "*.rego" {
  ignore comments "#"
  ignore strings "\""
  warn TOO_MANY
    forbid "allow" "if" body:braces
    where count(body, ident "==" int) > 2
    message "too many"
}
"##,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.rego", "allow if { a == 1; b == 2; \"c == 3\" # d == 4\n}");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert!(diagnostics.is_empty());
}

#[test]
fn evaluate_source_count_with_named_pattern_in_fact_computed_field() {
    // Arrange.
    let plan = plan_for(
        r#"
source Rego from "*.rego" {
  pattern cond = ident "==" (int | str)
  fact Allow match "allow" "if" body:braces {
    conditions = count(body, cond)
  }
  warn TOO_MANY
    for each a in Allow
    where a.conditions > 2
    message "found {a.conditions}"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.rego", "allow if { a == 1; b == 2; c == 3 }");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(
        diagnostics.iter().map(|d| d.message.as_str()).collect::<Vec<_>>(),
        vec!["found 3"]
    );
}

#[test]
fn evaluate_source_count_for_each_field_directly_counts_matches() {
    // Arrange.
    let plan = plan_for(
        r#"
source Rego from "*.rego" {
  fact Allow match "allow" "if" body:braces
  warn TOO_MANY
    for each a in Allow
    where count(a.body, "==" ) > 1
    message "too many"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.rego", "allow if { a == 1 }\nallow if { a == 1; b == 2 }");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics.len(), 1);
}

#[test]
fn evaluate_source_negative_lookahead_flags_token_unless_followed() {
    // Arrange.
    let plan = plan_for(
        r#"
source Rego from "*.rego" {
  warn ALLOW_WITHOUT_IF
    forbid "allow" not followed by "if"
    message "missing if"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.rego", "allow if { x }\nallow { y }\nallow");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
    let lines: Vec<u32> = diagnostics
        .iter()
        .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
        .collect();

    // Assert.
    assert_eq!(lines, vec![2, 3]);
}

#[test]
fn evaluate_source_negative_lookahead_alternation_skips_all_branches() {
    // Arrange.
    let plan = plan_for(
        r#"
source s from "*.s" {
  warn BAD
    forbid "allow" not followed by ("if" | "else")
    message "bad"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.s", "allow if allow else allow other");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
    let spans: Vec<Span> = diagnostics.iter().map(|d| d.location.unwrap().span).collect();

    // Assert.
    assert_eq!(spans, vec![Span::new(20, 25)]);
}

#[test]
fn evaluate_source_positive_lookahead_keeps_span_and_allows_overlap() {
    // Arrange.
    let plan = plan_for(
        r#"
source s from "*.s" {
  warn DOUBLE_A
    forbid "a" followed by "a"
    message "pair"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.s", "a a a");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
    let spans: Vec<Span> = diagnostics.iter().map(|d| d.location.unwrap().span).collect();

    // Assert.
    assert_eq!(spans, vec![Span::new(0, 1), Span::new(2, 3)]);
}

#[test]
fn evaluate_source_negative_lookahead_respects_comments_and_unknown_gaps() {
    // Arrange.
    let plan = plan_for(
        r#"
source s from "*.s" {
  ignore comments "/*".."*/"
  warn BAD
    forbid "allow" not followed by "if"
    message "bad"
}
"#,
    );

    let mut sources = SourceTable::new();
    let id = sources.add("a.s", "allow /* ok */ if\nallow ??? if");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
    let lines: Vec<u32> = diagnostics
        .iter()
        .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
        .collect();

    // Assert.
    assert_eq!(lines, vec![2]);
}

#[test]
fn evaluate_source_negative_lookahead_sees_isolated_str_token() {
    // Arrange.
    let plan = plan_for(
        r#"
source s from "*.s" {
  warn NO_MSG
    forbid "log" not followed by str
    message "missing message"
}
"#,
    );

    let mut sources = SourceTable::new();
    let id = sources.add("a.s", "log \"ok\"\nlog x");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
    let lines: Vec<u32> = diagnostics
        .iter()
        .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
        .collect();

    // Assert.
    assert_eq!(lines, vec![2]);
}

#[test]
fn evaluate_source_negative_lookahead_in_sequence_filters_next_token() {
    // Arrange.
    let plan = plan_for(
        r#"
source s from "*.s" {
  warn BAD
    forbid "allow" not followed by "if" next:ident
    message "bad {next}"
}
"#,
    );

    let mut sources = SourceTable::new();
    let id = sources.add("a.s", "allow if x\nallow rule");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
    let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();

    // Assert.
    assert_eq!(messages, vec!["bad rule"]);
}

#[test]
fn evaluate_source_negative_lookbehind_flags_unless_preceded() {
    // Arrange.
    let plan = plan_for(
        r#"
source s from "*.s" {
  warn BARE_EVAL
    forbid not preceded by "unsafe" "eval"
    message "bare eval"
}
"#,
    );

    let mut sources = SourceTable::new();
    let id = sources.add("a.s", "eval\nunsafe eval\nsafe eval");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
    let lines: Vec<u32> = diagnostics
        .iter()
        .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
        .collect();

    // Assert.
    assert_eq!(lines, vec![1, 3]);
}

#[test]
fn evaluate_source_positive_lookbehind_reports_only_target_span() {
    // Arrange.
    let plan = plan_for(
        r#"
source s from "*.s" {
  warn PUB_CLASS
    forbid preceded by "public" "class"
    message "public class"
}
"#,
    );

    let mut sources = SourceTable::new();
    let id = sources.add("a.s", "class A\npublic class B");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
    let slices: Vec<&str> = diagnostics
        .iter()
        .map(|d| d.location.unwrap().span.slice(sources.get(id).text()))
        .collect();

    // Assert.
    assert_eq!(slices, vec!["class"]);
}

#[test]
fn evaluate_source_lookbehind_multi_token_and_variable_length_match() {
    // Arrange.
    let plan = plan_for(
        r#"
source s from "*.s" {
  warn VAR_EQ
    forbid preceded by ("var" ident+) "="
    message "eq"
}
"#,
    );

    let mut sources = SourceTable::new();
    let id = sources.add("a.s", "x = 1\nvar a b = 2");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
    let lines: Vec<u32> = diagnostics
        .iter()
        .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
        .collect();

    // Assert.
    assert_eq!(lines, vec![2]);
}

#[test]
fn evaluate_source_lookbehind_respects_comments_and_unknown_gaps() {
    // Arrange.
    let plan = plan_for(
        r#"
source s from "*.s" {
  ignore comments "/*".."*/"
  warn BARE_EVAL
    forbid not preceded by "unsafe" "eval"
    message "bare eval"
}
"#,
    );

    let mut sources = SourceTable::new();
    let id = sources.add("a.s", "unsafe /* ok */ eval\nunsafe ??? eval");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
    let lines: Vec<u32> = diagnostics
        .iter()
        .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
        .collect();

    // Assert.
    assert_eq!(lines, vec![2]);
}

#[test]
fn evaluate_source_lookbehind_fixed_multi_token_sequence() {
    // Arrange.
    let plan = plan_for(
        r#"
source s from "*.s" {
  warn BAD_FN
    forbid not preceded by ("public" "static") "fn"
    message "bad fn"
}
"#,
    );

    let mut sources = SourceTable::new();
    let id = sources.add("a.s", "public static fn a\nstatic fn b\npublic fn c");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
    let lines: Vec<u32> = diagnostics
        .iter()
        .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
        .collect();

    // Assert.
    assert_eq!(lines, vec![2, 3]);
}

#[test]
fn evaluate_source_assertions_work_inside_count_and_contains() {
    // Arrange.
    let plan = plan_for(
        r#"
source s from "*.s" {
  pattern guard = "if"
  warn BAD
    forbid body:braces
    where count(body, "allow" not followed by guard) == 1
      && body contains (not preceded by "safe" "eval")
    message "bad"
}
"#,
    );

    let mut sources = SourceTable::new();
    let id = sources.add(
        "a.s",
        "{ allow if x; eval }\n{ allow { y }; safe eval }\n{ allow { y }; eval }",
    );

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
    let lines: Vec<u32> = diagnostics
        .iter()
        .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
        .collect();

    // Assert.
    assert_eq!(lines, vec![3]);
}

#[test]
fn evaluate_source_quantify_all_checks_every_statement_ending() {
    // Arrange.
    let plan = plan_for(
        r#"
source s from "*.s" {
  ignore comments "//"
  ignore strings "\""
  warn MISSING_SEMI
    forbid "fn" name:ident parens body:braces
    where !all stmt in body by "\n" (stmt.endsWith(";"))
    message "missing semicolon in {name}"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add(
        "a.s",
        "fn ok() {\n  let a = 1; // comment\n  return a;\n}\nfn bad() {\n  let a = 1;\n  return a\n}",
    );

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
    let lines: Vec<u32> = diagnostics
        .iter()
        .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
        .collect();

    // Assert.
    assert_eq!(lines, vec![5]);
}

#[test]
fn evaluate_source_quantify_any_and_none_support_contains_on_items() {
    // Arrange.
    let plan = plan_for(
        r#"
source s from "*.s" {
  ignore comments "//"
  ignore strings "\""
  warn UNSAFE_BODY
    forbid "fn" name:ident parens body:braces
    where any stmt in body by ";" (stmt contains ("eval" "("))
      && none stmt in body by ";" (stmt == "allow_eval")
    message "unsafe {name}"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add(
        "a.s",
        "fn safe() { let x = \"eval(\"; }\nfn allowed() { allow_eval; eval(x); }\nfn bad() { let a = 1; eval(a); }",
    );

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
    let lines: Vec<u32> = diagnostics
        .iter()
        .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
        .collect();

    // Assert.
    assert_eq!(lines, vec![3]);
}

#[test]
fn evaluate_source_quantify_empty_group_follows_standard_vacuous_truth() {
    // Arrange.
    let plan = plan_for(
        r#"
source s from "*.s" {
  warn ALL_EMPTY
    forbid body:braces
    where all s in body by ";" (s == "x")
      && none s in body by ";" (s == "x")
      && !any s in body by ";" (s == "x")
    message "vacuous"
}
"#,
    );

    let mut sources = SourceTable::new();
    let id = sources.add("a.s", "{ }");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics.len(), 1);
}

#[test]
fn evaluate_source_quantify_supports_nesting_without_shadowing_outer_var() {
    // Arrange.
    let plan = plan_for(
        r#"
source s from "*.s" {
  warn BAD
    forbid body:braces
    where any stmt in body by ";" (
      any arg in stmt by "," (arg == "bad") && stmt.startsWith("call")
    )
    message "nested"
}
"#,
    );

    let mut sources = SourceTable::new();
    let id = sources.add("a.s", "{ ok: a, bad; }\n{ call: a, bad; }");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
    let lines: Vec<u32> = diagnostics
        .iter()
        .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
        .collect();

    // Assert.
    assert_eq!(lines, vec![2]);
}

#[test]
fn evaluate_source_item_indexes_positive_negative_and_out_of_range() {
    // Arrange.
    let plan = plan_for(
        r#"
source s from "*.s" {
  ignore strings "\""
  warn SECOND_RETURN
    forbid "fn" name:ident parens body:braces
    where item(body, ";", 1) == "return 0"
      && item(body, ";", -1).startsWith("return")
      && item(body, ";", 9) == ""
    message "second is return 0"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add(
        "a.s",
        "fn a() { foo(1, 2); return 0; }\nfn b() { return 0; foo(1, 2); }",
    );

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
    let lines: Vec<u32> = diagnostics
        .iter()
        .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
        .collect();

    // Assert.
    assert_eq!(lines, vec![1]);
}

#[test]
fn evaluate_source_item_count_counts_only_top_level_items() {
    // Arrange.
    let plan = plan_for(
        r#"
source s from "*.s" {
  ignore comments "//"
  ignore strings "\""
  warn TOO_MANY_ARGS
    forbid name:ident args:parens
    where item_count(args, ",") > 2
    message "too many"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.s", "ok(f(1, 2), \"a,b\")\nbad(1, 2, 3)");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();
    let lines: Vec<u32> = diagnostics
        .iter()
        .map(|d| sources.get(id).position(d.location.unwrap().span.start).line)
        .collect();

    // Assert.
    assert_eq!(lines, vec![2]);
}

#[test]
fn evaluate_source_long_repetition_does_not_overflow_worker_stack() {
    // Arrange.
    let plan = plan_for(
        r#"
source json from "**/*.json" {
  preset json
  pattern value = str | "-"? int ("." int)? | ident | braces | brackets
  pattern other_setting = not followed by ("\"subscription_id\"" ":" str) str ":" value
  error MISSING_SUBSCRIPTION_ID
    forbid not preceded by ":" "{" (other_setting ",")* setting:("\"cicd\"" ":" braces) ("," other_setting)* "}"
    report setting
    message "Missing subscription_id."
}
"#,
    );
    let mut entries: Vec<String> = (0..1500).map(|idx| format!("\"k{idx}\": {idx}")).collect();
    entries.push("\"cicd\": {\"process-group\": \"default\"}".to_string());
    let text = format!("{{{}}}", entries.join(", "));
    let mut sources = SourceTable::new();
    let id = sources.add("dev.tfvars.json", text);
    let file = sources.get(id);

    // Act.
    let diagnostics = std::thread::scope(|scope| {
        scope
            .spawn(|| evaluate_source(&plan, file))
            .join()
            .expect("worker thread panicked")
    })
    .unwrap();

    // Assert.
    assert_eq!(diagnostics.len(), 1);
}

#[test]
fn evaluate_source_unclosed_generic_repetition_does_not_overflow_worker_stack() {
    // Arrange.
    let plan = plan_for(
        r#"
source cs from "**/*.cs" {
  preset csharp
  pattern generic = "<" (ident | "." | "," | "?" | "<" | ">" | brackets | parens)* ">"
  warn LONG_GENERIC forbid generic message "generic"
}
"#,
    );

    let items: Vec<&str> = std::iter::repeat_n("a", 2000).collect();
    let text = format!("< {}", items.join(", "));
    let mut sources = SourceTable::new();
    let id = sources.add("big.cs", text);
    let file = sources.get(id);

    // Act.
    let diagnostics = std::thread::scope(|scope| {
        scope
            .spawn(|| evaluate_source(&plan, file))
            .join()
            .expect("worker thread panicked")
    })
    .unwrap();

    // Assert.
    assert!(diagnostics.is_empty());
}

#[test]
fn evaluate_source_count_recursive_generic_parameters_flags_excess_count() {
    // Arrange.
    let plan = plan_for(
        r#"
source Methods from "**/*.cs" {
  preset csharp
  pattern generic = "<" (ident | "." | "," | "?" | brackets | parens | generic)* ">"
  pattern type = (ident ("." ident)* generic? | parens) ("?" | brackets)*
  pattern parameter = type ident

  warn TOO_MANY_PARAMETERS
    forbid "public" type name:ident parameters:parens
    where count(parameters, parameter) > 5
    message "'{name}' has more than 5 parameters."
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add(
        "Service.cs",
        concat!(
            "public void Ok(Dictionary<string, List<int>> a, int b, int c, int d, int e) {}\n",
            "public void TooMany(",
            "Dictionary<string, List<Func<int, (string, bool?)[]>>> a, ",
            "System.Collections.Generic.IEnumerable<int?> b, ",
            "int c, string[] d, bool e, (int, int) f) {}"
        ),
    );

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(
        diagnostics.iter().map(|d| d.message.as_str()).collect::<Vec<_>>(),
        vec!["'TooMany' has more than 5 parameters."]
    );
}

#[test]
fn evaluate_source_count_mutually_recursive_patterns_matches_nested_input() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  pattern a = "(" b ")" | "x"
  pattern b = "[" a "]" | a
  warn R forbid body:braces where count(body, a) == 2 message "matched"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "{ ([(x)]) x }");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics.len(), 1);
}

#[test]
fn evaluate_source_contains_named_pattern_matches_in_forbid() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  pattern flat = "<" (ident | ",")* ">"
  warn R forbid all:parens where all contains (flat) message "matched"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "(A<int> x) (y)");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics.len(), 1);
}

#[test]
fn evaluate_source_does_not_contain_named_pattern_skips_matching_group() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  pattern flat = "<" (ident | ",")* ">"
  warn R forbid all:parens where all does not contain (flat) message "missing"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "(A<int> x) (y)");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(
        diagnostics
            .iter()
            .map(|d| d.location.unwrap().span.slice(sources.get(id).text()))
            .collect::<Vec<_>>(),
        vec!["(y)"]
    );
}

#[test]
fn evaluate_source_contains_recursive_pattern_matches_in_for_each() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  pattern generic = "<" (ident | "," | generic)* ">"
  fact Sig match name:ident args:parens
  warn R for each s in Sig where s.args contains (generic) message "{s.name}"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "Hit(A<B<C<int>>> x) Miss(int y)");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(
        diagnostics.iter().map(|d| d.message.as_str()).collect::<Vec<_>>(),
        vec!["Hit"]
    );
}

#[test]
fn evaluate_source_forbid_nested_match_supports_named_and_recursive_patterns() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  pattern generic = "<" (ident | "," | generic)* ">"
  pattern param = ident generic ident
  warn R forbid "fn" braces match (p:param) message "{p}"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "fn { Map<string, List<int>> items; int plain }");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(
        diagnostics.iter().map(|d| d.message.as_str()).collect::<Vec<_>>(),
        vec!["Map<string, List<int>> items"]
    );
}

#[test]
fn evaluate_source_count_deeply_nested_recursive_pattern_matches_all_levels() {
    // Arrange.
    let plan = plan_for(
        r#"
source x from "*.x" {
  pattern generic = "<" (ident | "," | generic)* ">"
  warn R forbid all:parens where count(all, generic) == 2 message "ok"
}
"#,
    );
    let mut sources = SourceTable::new();
    let id = sources.add("a.x", "(<<<<<<<<<<int>>>>>>>>>> <a, <b, <c>>>)");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert_eq!(diagnostics.len(), 1);
}

#[test]
fn evaluate_source_fact_rule_exposes_integer_start_and_end_metadata() {
    // Arrange.
    let def = r#"
source txt from "**/*.txt" {
  fact Tag match "tag" ":" name:ident
  info TAG
    for each t in Tag
    where t.start > 0 && t.end > t.start
    message "{t.name}:{t.start}..{t.end}"
}
"#;
    let ast = parse_definition(def).unwrap();
    let mut interner = Interner::new();
    let plan = lower_source(&ast, &mut interner).unwrap();
    let mut sources = SourceTable::new();
    let id = sources.add("a.txt", "xx tag:one");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();

    assert_eq!(messages, vec!["one:3..10"]);
}

#[test]
fn evaluate_source_forbid_compares_and_calculates_int_captures_numerically() {
    // Arrange.
    let def = r#"
source txt from "**/*.txt" {
  info ORDER
    forbid "f" a:int b:int
    where a > b
    message "{a}>{b}"

  info ADD
    forbid "add" a:int b:int
    where a + b == 90 && a - b == 30 && a + 1 == 61 && a - 1 == 59
    message "{a},{b}"

  info RAW
    forbid "raw" a:int
    where a > 5
    message "{a}"
}
"#;
    let ast = parse_definition(def).unwrap();
    let mut interner = Interner::new();
    let plan = lower_source(&ast, &mut interner).unwrap();
    let mut sources = SourceTable::new();
    let id = sources.add("a.txt", "f 9 10\nf 10 9\nadd 60 30\nraw 007\n");

    // Act.
    let diagnostics = evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
    assert_eq!(messages, vec!["10>9", "60,30", "007"]);
}
