// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Unit tests for `WhereExpr` evaluation.
use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::{EvalCtx, Value};
use crate::plan::lower::{LowerCtx, lower_expr};
use crate::{IgnoreRules, Interner, SourceTable, evaluate_queries, extract_facts, lower_query_rules};
use crate::{lower_source, parse_definition, parse_definition_file};

fn eval_where(expr_text: &str, values: &[(&str, Value)]) -> Result<Value, String> {
    let def = format!(
        r#"
source s from "*.s" {{
  fact F match "x" {{
    out = {expr_text}
  }}
}}
"#
    );

    let parsed = parse_definition(&def).unwrap();
    let allowed: BTreeSet<String> = values.iter().map(|(k, _)| (*k).to_string()).collect();
    let tokens = HashMap::new();
    let patterns = HashMap::new();
    let lower_ctx = LowerCtx {
        custom_tokens: &tokens,
        pattern_indices: &patterns,
        pattern_decls: &[],
    };

    let lowered = lower_expr(&parsed.fact_decls[0].computed[0].expr, &allowed, &lower_ctx).unwrap();
    let value_map: BTreeMap<String, Value> = values.iter().map(|(k, v)| ((*k).to_string(), v.clone())).collect();
    let captures = BTreeMap::new();

    lowered.eval_with(EvalCtx {
        captures: &captures,
        values: Some(&value_map),
        source: "",
        ignore: IgnoreRules::default(),
        patterns: &[],
        cross_facts: None,
    })
}

#[test]
fn eval_with_plus_and_minus_on_integers_returns_int() {
    // Arrange.
    let values = [("a", Value::Int(10))];

    // Act.
    let added = eval_where("a + 5", &values).unwrap();
    let subtracted = eval_where("a - 3", &values).unwrap();

    // Assert.
    assert_eq!((added, subtracted), (Value::Int(15), Value::Int(7)));
}

#[test]
fn eval_with_plus_on_strings_still_concatenates() {
    // Arrange.
    let values = [("a", Value::Str("foo".to_string()))];

    // Act.
    let result = eval_where(r#"a + "bar""#, &values).unwrap();

    // Assert.
    assert_eq!(result, Value::Str("foobar".to_string()));
}

#[test]
fn eval_with_mixed_or_string_minus_returns_error() {
    // Arrange.
    let values = [("s", Value::Str("a".to_string())), ("n", Value::Int(1))];

    // Act.
    let str_plus_int = eval_where("s + n", &values);
    let int_plus_str = eval_where("n + s", &values);
    let str_minus_str = eval_where("s - s", &values);
    let int_minus_str = eval_where("n - s", &values);

    // Assert.
    assert!(str_plus_int.is_err());
    assert!(int_plus_str.is_err());
    assert!(str_minus_str.is_err());
    assert!(int_minus_str.is_err());
}

#[test]
fn eval_with_plus_and_minus_are_left_associative() {
    // Arrange.
    let values = [];

    // Act.
    let subs = eval_where("10 - 3 - 2", &values).unwrap();
    let mixed = eval_where("10 - 3 + 1", &values).unwrap();

    // Assert.
    assert_eq!((subs, mixed), (Value::Int(5), Value::Int(8)));
}

#[test]
fn eval_with_negative_literals_and_spacing_variants_evaluate_correctly() {
    // Arrange.
    let values = [("a", Value::Int(10))];

    // Act.
    let neg = eval_where("-1", &values).unwrap();
    let spaced = eval_where("a - 1", &values).unwrap();
    let left_space = eval_where("a -1", &values).unwrap();
    let tight = eval_where("a-1", &values).unwrap();
    let double_neg = eval_where("a - -1", &values).unwrap();

    // Assert.
    assert_eq!(
        (neg, spaced, left_space, tight, double_neg),
        (
            Value::Int(-1),
            Value::Int(9),
            Value::Int(9),
            Value::Int(9),
            Value::Int(11)
        )
    );
}

#[test]
fn eval_with_checked_overflow_returns_error() {
    // Arrange.
    let values = [("max", Value::Int(i64::MAX)), ("min", Value::Int(i64::MIN))];

    // Act.
    let add_overflow = eval_where("max + 1", &values);
    let sub_overflow = eval_where("min - 1", &values);

    // Assert.
    assert!(add_overflow.unwrap_err().contains("integer overflow"));
    assert!(sub_overflow.unwrap_err().contains("integer overflow"));
}

#[test]
fn eval_with_line_span_subtraction_in_top_level_for_each_filters_long_blocks() {
    // Arrange.
    let def = r#"
source Code from "*.code" {
  fact Block match "fn" name:ident braces
}
warn LONG_BLOCK
  for each r in Code.Block
  where r.end_line - r.line > 2
  message "Block '{r.name}' spans too many lines."
"#;
    let parsed = parse_definition_file(def).unwrap();
    let mut interner = Interner::new();
    let plan = lower_source(parsed.source.as_ref().unwrap(), &mut interner).unwrap();
    let queries = lower_query_rules(&parsed.query_rules, std::slice::from_ref(&plan), &[], &mut interner).unwrap();
    let mut sources = SourceTable::new();
    let id = sources.add("a.code", "fn short {\n}\nfn long {\n  a\n  b\n}\n");
    let facts = BTreeMap::from([("Code".to_string(), extract_facts(&plan, sources.get(id)).unwrap())]);

    // Act.
    let diagnostics = evaluate_queries(&queries, &facts).unwrap();

    // Assert.
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].message, "Block 'long' spans too many lines.");
}

#[test]
fn eval_with_has_comment_respects_source_comment_and_string_rules() {
    // Arrange.
    let def = r##"
source Py from "*.py" {
  ignore comments "#"
  ignore strings "\""
  warn EMPTY_BLOCK
    forbid block:("def" ident parens ":" newline+ "pass")
    where !has_comment(block)
    message "Empty function."
}
test "Skips block with hash comment." on Py """
  def commented():
      # intentional
      pass
""" expect none
test "Flags block with hash only inside string." on Py """
  def real():
      pass
""" expect EMPTY_BLOCK at 1
"##;
    let parsed = parse_definition_file(def).unwrap();
    let mut interner = Interner::new();
    let plan = lower_source(parsed.source.as_ref().unwrap(), &mut interner).unwrap();

    // Act.
    let results = crate::run_tests(&plan, &parsed.tests, &interner);

    // Assert.
    assert!(results.iter().all(|result| result.is_passed()));
}

#[test]
fn eval_with_has_comment_ignores_markers_inside_strings() {
    // Arrange.
    let def = r#"
source Code from "*.cs" {
  ignore comments "//", "/*".."*/"
  ignore strings "\"" except "$\"".."{"
  warn HAS_COMMENT
    forbid block:braces
    where has_comment(block)
    message "Found comment."
}
"#;
    let parsed = parse_definition_file(def).unwrap();
    let mut interner = Interner::new();
    let plan = lower_source(parsed.source.as_ref().unwrap(), &mut interner).unwrap();
    let mut sources = SourceTable::new();
    let str_id = sources.add("url.cs", r#"{ var u = "http://example.com"; }"#);
    let interp_id = sources.add("interp.cs", r#"{ var u = $"{x /* real */}"; }"#);

    // Act.
    let str_diags = crate::evaluate_source(&plan, sources.get(str_id)).unwrap();
    let interp_diags = crate::evaluate_source(&plan, sources.get(interp_id)).unwrap();

    // Assert.
    assert!(str_diags.is_empty());
    assert_eq!(interp_diags.len(), 1);
}

#[test]
fn eval_with_has_comment_without_ignore_comments_returns_false() {
    // Arrange.
    let def = r#"
source Plain from "*.txt" {
  warn HAS_COMMENT
    forbid block:braces
    where has_comment(block)
    message "Found comment."
}
"#;
    let parsed = parse_definition_file(def).unwrap();
    let mut interner = Interner::new();
    let plan = lower_source(parsed.source.as_ref().unwrap(), &mut interner).unwrap();
    let mut sources = SourceTable::new();
    let id = sources.add("a.txt", "{ // not ignored }");

    // Act.
    let diags = crate::evaluate_source(&plan, sources.get(id)).unwrap();

    // Assert.
    assert!(diags.is_empty());
}

#[test]
fn lower_group_rule_rejects_has_comment() {
    // Arrange.
    let def = r#"
source Code from "*.cs" {
  fact Block match "x"
}
warn BAD
  group Code.Block by (file.dir)
  where has_comment(file.dir)
  message "bad"
"#;
    let parsed = parse_definition_file(def).unwrap();
    let mut interner = Interner::new();
    let plan = lower_source(parsed.source.as_ref().unwrap(), &mut interner).unwrap();

    // Act.
    let err = crate::lower_group_rules(&parsed.group_rules, &[plan], &mut interner).unwrap_err();

    // Assert.
    assert_eq!(err.message, "'has_comment(...)' cannot be used in a 'group' rule");
}

#[test]
fn eval_with_quantify_pattern_none_checks_every_middle_match_with_define() {
    // Arrange.
    let def = r#"
define same_root(a, b) = a.first(".") == b.first(".")
source S from "*.s" {
  pattern stmt = "use" ident ("." ident)* ";"
  warn SPLIT_GROUP
    forbid first:("use" f:ident ("." ident)* ";")
      newline+
      mid:(stmt (newline+ stmt)*)
      newline newline+
      second:("use" s:ident ("." ident)* ";")
    where same_root(f, s)
      && none u in mid matching ("use" r:(ident ("." ident)*) ";") (same_root(f, u.r))
    message "split"
}
test "Flags simple split group." on S """
  use A.One;

  use B.One;

  use A.Two;
""" expect SPLIT_GROUP at 1
test "Flags inner split starting at A.Middle without moving A.Two past it." on S """
  use A.One;

  use B.One;
  use A.Middle;
  use C.One;

  use A.Two;
""" expect SPLIT_GROUP at 4
"#;
    let parsed = parse_definition_file(def).unwrap();
    let defines = crate::DefineEnv::compile(&parsed.defines).unwrap();
    let mut interner = Interner::new();
    let plan = crate::lower_source_with_defines(parsed.source.as_ref().unwrap(), &defines, &mut interner).unwrap();

    // Act.
    let results = crate::run_tests(&plan, &parsed.tests, &interner);

    // Assert.
    assert!(results.iter().all(|result| result.is_passed()), "{results:?}");
}

#[test]
fn eval_with_quantify_pattern_handles_zero_matches_and_int_captures() {
    // Arrange.
    let def = r#"
source S from "*.s" {
  warn ALL_EMPTY forbid b:braces where all u in b matching (ident) (false) message "all"
  warn ANY_EMPTY forbid b:braces where any u in b matching (ident) (true) message "any"
  warn BIG_NUM forbid b:braces where any u in b matching (n:int) (u.n > 10) message "big"
}
"#;
    let parsed = parse_definition_file(def).unwrap();
    let mut interner = Interner::new();
    let plan = lower_source(parsed.source.as_ref().unwrap(), &mut interner).unwrap();
    let mut sources = SourceTable::new();
    let empty_id = sources.add("empty.s", "{}");
    let nums_id = sources.add("nums.s", "{ 2 20 }");

    // Act.
    let empty_diags = crate::evaluate_source(&plan, sources.get(empty_id)).unwrap();
    let nums_diags = crate::evaluate_source(&plan, sources.get(nums_id)).unwrap();

    // Assert.
    assert_eq!(empty_diags.len(), 1);
    assert_eq!(empty_diags[0].message, "all");
    let msgs: Vec<&str> = nums_diags.iter().map(|d| d.message.as_str()).collect();

    assert_eq!(msgs, vec!["all", "big"]);
}

#[test]
fn lower_quantify_pattern_rejects_optional_capture() {
    // Arrange.
    let def = r#"
source S from "*.s" {
  warn BAD forbid b:braces where any u in b matching ((k:ident)?) (u.k == "x") message "m"
}
"#;
    let parsed = parse_definition_file(def).unwrap();
    let mut interner = Interner::new();

    // Act.
    let err = lower_source(parsed.source.as_ref().unwrap(), &mut interner).unwrap_err();

    // Assert.
    assert!(err.message.contains("not guaranteed to match"));
}
