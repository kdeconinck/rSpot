// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! End-to-end characterization tests for expression formatting, `define` expansion, and parser errors.
use std::error::Error;

use rspot_core::{
    BuiltinToken, CmpOp, CrossFactQueryAst, DefParseError, DefineEnv, DerivedKeyPairAst, ExprAst, FactRefAst,
    JoinRelation, LiteralAst, PatternItemAst, QuantifierKind, SourceAst, Span, StringMethod, collect_define_expansions,
    format_expr_ast, parse_definition_file,
};

fn sp() -> Span {
    Span::new(0, 1)
}

fn lit(value: &str) -> LiteralAst {
    LiteralAst {
        value: value.to_string(),
        span: sp(),
    }
}

fn cap(name: &str) -> ExprAst {
    ExprAst::Capture {
        name: name.to_string(),
        span: sp(),
    }
}

fn fact_ref(source: &str, fact: &str) -> FactRefAst {
    FactRefAst {
        source_name: source.to_string(),
        fact_name: fact.to_string(),
        span: sp(),
    }
}

fn query(relation: JoinRelation, on: Vec<DerivedKeyPairAst>) -> CrossFactQueryAst {
    CrossFactQueryAst {
        relation,
        target: fact_ref("Src", "Fact"),
        on,
    }
}

#[test]
fn def_parse_error_display_and_error_trait() {
    // Arrange.
    let err = DefParseError::new("bad token", Span::new(2, 5));

    // Act.
    let actual = (err.to_string(), err.source().is_none(), err.span);

    // Assert.
    assert_eq!(actual, ("bad token".to_string(), true, Span::new(2, 5)));
}

#[test]
fn format_expr_ast_formats_boolean_comparison_in_and_arithmetic() {
    // Arrange.
    let expr = ExprAst::And(
        Box::new(ExprAst::Not(Box::new(ExprAst::Bool(false)))),
        Box::new(ExprAst::Or(
            Box::new(ExprAst::Compare {
                op: CmpOp::LtEq,
                left: Box::new(ExprAst::Sub(Box::new(ExprAst::Int(5)), Box::new(ExprAst::Int(2)))),
                right: Box::new(ExprAst::Int(3)),
            }),
            Box::new(ExprAst::In {
                value: Box::new(cap("k")),
                items: vec![
                    ExprAst::String("a\"b\\c\n\r\t".to_string()),
                    ExprAst::String("z".to_string()),
                ],
                negated: true,
            }),
        )),
    );

    // Act.
    let rendered = format_expr_ast(&expr);

    // Assert.
    assert_eq!(rendered, r#"!false && (5 - 2 <= 3 || k not in ("a\"b\\c\n\r\t", "z"))"#);
}

#[test]
fn format_expr_ast_formats_all_comparison_operators() {
    // Arrange.
    let ops = [CmpOp::Eq, CmpOp::NotEq, CmpOp::Lt, CmpOp::LtEq, CmpOp::Gt, CmpOp::GtEq];

    // Act.
    let actual: Vec<String> = ops
        .iter()
        .map(|&op| {
            format_expr_ast(&ExprAst::Compare {
                op,
                left: Box::new(cap("a")),
                right: Box::new(cap("b")),
            })
        })
        .collect();

    // Assert.
    assert_eq!(actual, vec!["a == b", "a != b", "a < b", "a <= b", "a > b", "a >= b"]);
}

#[test]
fn format_expr_ast_formats_contains_count_and_all_pattern_items() {
    // Arrange.
    let pattern = vec![
        PatternItemAst::Literal(lit("fn")),
        PatternItemAst::Builtin {
            kind: BuiltinToken::Ident,
            span: sp(),
        },
        PatternItemAst::Named {
            name: "Params".to_string(),
            span: sp(),
        },
        PatternItemAst::Ellipsis { span: sp() },
        PatternItemAst::Seq(vec![
            PatternItemAst::Literal(lit("a")),
            PatternItemAst::Literal(lit("b")),
        ]),
        PatternItemAst::Alt(vec![
            PatternItemAst::Literal(lit("x")),
            PatternItemAst::Literal(lit("y")),
        ]),
        PatternItemAst::Optional(Box::new(PatternItemAst::Literal(lit("?")))),
        PatternItemAst::ZeroOrMore(Box::new(PatternItemAst::Literal(lit("*")))),
        PatternItemAst::OneOrMore(Box::new(PatternItemAst::Literal(lit("+")))),
        PatternItemAst::Capture {
            name: "c".to_string(),
            name_span: sp(),
            inner: Box::new(PatternItemAst::Literal(lit("v"))),
        },
        PatternItemAst::Lookahead {
            negated: false,
            inner: Box::new(PatternItemAst::Literal(lit(";"))),
            span: sp(),
        },
        PatternItemAst::Lookahead {
            negated: true,
            inner: Box::new(PatternItemAst::Literal(lit(","))),
            span: sp(),
        },
        PatternItemAst::Lookbehind {
            negated: false,
            inner: Box::new(PatternItemAst::Literal(lit("("))),
            span: sp(),
        },
        PatternItemAst::Lookbehind {
            negated: true,
            inner: Box::new(PatternItemAst::Literal(lit(")"))),
            span: sp(),
        },
    ];
    let expr = ExprAst::Contains {
        target: "body".to_string(),
        target_span: sp(),
        pattern: pattern.clone(),
        negated: true,
    };
    let count_expr = ExprAst::Count {
        target: "body".to_string(),
        target_span: sp(),
        pattern,
    };

    // Act.
    let actual = (format_expr_ast(&expr), format_expr_ast(&count_expr));

    // Assert.
    let expected_pat = concat!(
        r#""fn" ident Params ... "a" "b" ("x" | "y") "?"? "*"* "+"+ c:"v" "#,
        r#"followed by ";" not followed by "," preceded by "(" not preceded by ")""#,
    );
    assert_eq!(
        actual,
        (
            format!("body does not contain ({expected_pat})"),
            format!("count(body, {expected_pat})"),
        )
    );
}

#[test]
fn format_expr_ast_formats_group_quantifiers_items_and_cross_fact_forms() {
    // Arrange.
    let exprs = [
        ExprAst::GroupCount { fact: None, span: sp() },
        ExprAst::GroupCount {
            fact: Some(fact_ref("S", "F")),
            span: sp(),
        },
        ExprAst::GroupSum {
            field: lit("n"),
            span: sp(),
        },
        ExprAst::Quantify {
            kind: QuantifierKind::All,
            var: "x".to_string(),
            target: "t".to_string(),
            target_span: sp(),
            separator: ",".to_string(),
            separator_span: sp(),
            predicate: Box::new(ExprAst::Bool(true)),
        },
        ExprAst::Quantify {
            kind: QuantifierKind::Any,
            var: "x".to_string(),
            target: "t".to_string(),
            target_span: sp(),
            separator: ",".to_string(),
            separator_span: sp(),
            predicate: Box::new(ExprAst::Bool(true)),
        },
        ExprAst::Quantify {
            kind: QuantifierKind::None,
            var: "x".to_string(),
            target: "t".to_string(),
            target_span: sp(),
            separator: ",".to_string(),
            separator_span: sp(),
            predicate: Box::new(ExprAst::Bool(false)),
        },
        ExprAst::Item {
            target: "t".to_string(),
            target_span: sp(),
            separator: "/".to_string(),
            separator_span: sp(),
            index: Box::new(ExprAst::Int(0)),
        },
        ExprAst::ItemCount {
            target: "t".to_string(),
            target_span: sp(),
            separator: "/".to_string(),
            separator_span: sp(),
        },
        ExprAst::HasComment {
            target: "t".to_string(),
            target_span: sp(),
        },
        ExprAst::QuantifyPattern {
            kind: QuantifierKind::None,
            var: "u".to_string(),
            target: "t".to_string(),
            target_span: sp(),
            pattern: vec![PatternItemAst::Named {
                name: "item_pat".to_string(),
                span: sp(),
            }],
            pattern_span: sp(),
            predicate: Box::new(ExprAst::Bool(false)),
        },
        ExprAst::ExistsFact {
            query: query(JoinRelation::Within, vec![]),
        },
        ExprAst::CountFact {
            query: query(
                JoinRelation::Before,
                vec![DerivedKeyPairAst {
                    left: lit("a"),
                    right: lit("a"),
                }],
            ),
        },
        ExprAst::SumFact {
            query: query(
                JoinRelation::After,
                vec![DerivedKeyPairAst {
                    left: lit("a"),
                    right: lit("b"),
                }],
            ),
            field: lit("val"),
        },
        ExprAst::LookupFact {
            query: query(JoinRelation::SameLine, vec![]),
            field: lit("lbl"),
        },
        ExprAst::Format {
            template: lit("hi {x}"),
        },
        ExprAst::Resolve {
            text: Box::new(cap("raw")),
            target: fact_ref("Cfg", "Var"),
            key: lit("k"),
            value: lit("v"),
            open: None,
            close: None,
        },
        ExprAst::Resolve {
            text: Box::new(cap("raw")),
            target: fact_ref("Cfg", "Var"),
            key: lit("k"),
            value: lit("v"),
            open: Some(lit("${")),
            close: Some(lit("}")),
        },
        ExprAst::CallDefine {
            name: "helper".to_string(),
            span: sp(),
            args: vec![ExprAst::Int(1), cap("y")],
        },
        ExprAst::Call {
            receiver: Box::new(cap("s")),
            method: StringMethod::StartsWith,
            args: vec![ExprAst::String("pre".to_string())],
            span: sp(),
        },
    ];

    // Act.
    let actual: Vec<String> = exprs.iter().map(format_expr_ast).collect();

    // Assert.
    assert_eq!(
        actual,
        vec![
            "count()",
            "count(S.F)",
            "sum(n)",
            r#"all x in t by "," (true)"#,
            r#"any x in t by "," (true)"#,
            r#"none x in t by "," (false)"#,
            r#"item(t, "/", 0)"#,
            r#"item_count(t, "/")"#,
            "has_comment(t)",
            "none u in t matching (item_pat) (false)",
            "exists within Src.Fact",
            "count(before Src.Fact on (a))",
            "sum(after Src.Fact on (a == b), val)",
            "lookup(same line as Src.Fact, lbl)",
            r#"format("hi {x}")"#,
            "resolve(raw, matching Cfg.Var on (k), v)",
            r#"resolve(raw, matching Cfg.Var on (k), v, "${", "}")"#,
            "helper(1, y)",
            r#"s.startsWith("pre")"#,
        ]
    );
}

#[test]
fn collect_define_expansions_empty_env_returns_empty() {
    // Arrange.
    let env = DefineEnv::empty();

    // Act.
    let expansions = collect_define_expansions(&[], &[], &[], &[], &[], &env);

    // Assert.
    assert!(expansions.is_empty());
}

#[test]
fn collect_define_expansions_records_all_owner_kinds() {
    // Arrange.
    let def = r#"
define is_bad(x) = x == "bad"
define norm(x) = x.lower()

source S from "*.s" {
  fact Item match "item" name:ident {
    key = norm(name)
  }
  warn R_FORBID forbid "bad" x:ident where is_bad(x) message "m"
  warn R_FACT for each i in Item where is_bad(i.key) message "m"
}

source T from "*.t" {
  fact Other match "other" name:ident
}

derive D.Joined from S.Item
  join T.Other as o on (name == name)
  where is_bad(name)
  {
    n = norm(name)
  }

error R_JOIN
  forbid S.Item matching T.Other on (name)
  unless is_bad(name)
  message "m"

error R_GROUP
  group S.Item by (name)
  where is_bad(name)
  message "m"

error R_QUERY
  for each i in S.Item
  where is_bad(i.key)
  message "m"
"#;
    let parsed = parse_definition_file(def).expect("definition should parse");
    let env = DefineEnv::compile(&parsed.defines).expect("defines should compile");
    let sources: Vec<&SourceAst> = parsed.all_sources().collect();

    // Act.
    let expansions = collect_define_expansions(
        &sources,
        &parsed.derive_rules,
        &parsed.join_rules,
        &parsed.group_rules,
        &parsed.query_rules,
        &env,
    );

    // Assert.
    let kinds: Vec<&str> = expansions.iter().map(|e| e.kind.as_str()).collect();
    assert_eq!(
        kinds,
        vec![
            "fact",
            "forbid",
            "fact_rule",
            "derive",
            "derive",
            "join",
            "group",
            "query"
        ]
    );
}

#[test]
fn define_env_expand_expr_handles_all_expression_shapes_and_shadowing() {
    // Arrange.
    let def = r#"
define wrap(x) = x + "!"
define flag() = true
"#;
    let parsed = parse_definition_file(def).expect("definition should parse");
    let env = DefineEnv::compile(&parsed.defines).expect("defines should compile");
    let call_x = ExprAst::CallDefine {
        name: "wrap".to_string(),
        span: sp(),
        args: vec![cap("x")],
    };
    let expr = ExprAst::And(
        Box::new(ExprAst::Quantify {
            kind: QuantifierKind::Any,
            var: "x".to_string(),
            target: "t".to_string(),
            target_span: sp(),
            separator: ",".to_string(),
            separator_span: sp(),
            predicate: Box::new(call_x.clone()),
        }),
        Box::new(ExprAst::Or(
            Box::new(ExprAst::Not(Box::new(ExprAst::CallDefine {
                name: "flag".to_string(),
                span: sp(),
                args: vec![],
            }))),
            Box::new(ExprAst::Compare {
                op: CmpOp::Eq,
                left: Box::new(ExprAst::Item {
                    target: "t".to_string(),
                    target_span: sp(),
                    separator: ",".to_string(),
                    separator_span: sp(),
                    index: Box::new(ExprAst::Sub(Box::new(ExprAst::Int(2)), Box::new(ExprAst::Int(1)))),
                }),
                right: Box::new(ExprAst::Resolve {
                    text: Box::new(call_x.clone()),
                    target: fact_ref("S", "F"),
                    key: lit("k"),
                    value: lit("v"),
                    open: None,
                    close: None,
                }),
            }),
        )),
    );

    // Act.
    let expanded = format_expr_ast(&env.expand_expr(&expr).expect("expand should succeed"));

    // Assert.
    assert!(expanded.contains(r#"x + "!""#) && expanded.contains("!true"));
}

#[test]
fn define_env_expand_expr_rejects_unknown_and_wrong_arity_calls() {
    // Arrange.
    let parsed = parse_definition_file("define f(x) = x\n").expect("should parse");
    let env = DefineEnv::compile(&parsed.defines).expect("should compile");
    let unknown = ExprAst::CallDefine {
        name: "missing".to_string(),
        span: sp(),
        args: vec![],
    };
    let bad_arity = ExprAst::CallDefine {
        name: "f".to_string(),
        span: sp(),
        args: vec![],
    };

    // Act.
    let unknown_msg = env.expand_expr(&unknown).expect_err("unknown").message;
    let arity_msg = env.expand_expr(&bad_arity).expect_err("arity").message;

    // Assert.
    assert_eq!(
        (unknown_msg, arity_msg),
        (
            "unknown definition 'missing'".to_string(),
            "definition 'f' expects 1 argument(s), got 0".to_string(),
        )
    );
}

#[test]
fn string_method_from_name_and_name_roundtrip_all_variants() {
    // Arrange.
    let expected = [
        ("unquote", 0),
        ("trim", 0),
        ("lower", 0),
        ("startsWith", 1),
        ("endsWith", 1),
        ("compact", 0),
        ("first", 1),
        ("last", 1),
        ("parts", 1),
        ("part", 2),
        ("includes", 1),
        ("length", 0),
        ("replace", 2),
        ("matches", 1),
        ("resolvePath", 1),
        ("indent", 1),
    ];

    // Act.
    let actual: Vec<(&'static str, usize)> = expected
        .iter()
        .map(|(name, _)| {
            let (method, arity) = StringMethod::from_name(name).expect("method should exist");
            (method.name(), arity)
        })
        .collect();

    // Assert.
    assert_eq!(actual, expected);
    assert!(StringMethod::from_name("unknown").is_none());
}

#[test]
fn file_set_env_compiles_resolves_and_rejects_duplicates_and_unknown_refs() {
    // Arrange.
    use rspot_core::FileSetEnv;
    let def = r#"
files App = "**/*.rs" excluding "**/target/**"
source s from App excluding "**/gen/**" {
  warn R forbid "x" message "m"
}
"#;
    let parsed = parse_definition_file(def).expect("should parse");
    let env = FileSetEnv::compile(&parsed.file_sets).expect("compile");
    let src = parsed.source.as_ref().expect("source");
    let dup_def = "files A = \"*.a\"\nfiles A = \"*.b\"\n";
    let dup_parsed = parse_definition_file(dup_def).expect("should parse");
    let missing_def = "source s from Missing { warn R forbid \"x\" message \"m\" }";
    let missing_parsed = parse_definition_file(missing_def).expect("should parse");

    // Act.
    let resolved = env.resolve_source(src).expect("resolve");
    let dup_err = FileSetEnv::compile(&dup_parsed.file_sets).expect_err("dup");
    let missing_err = FileSetEnv::empty()
        .resolve_source(missing_parsed.source.as_ref().expect("source"))
        .expect_err("missing");

    // Assert.
    assert_eq!(
        (
            env.is_empty(),
            env.sets().len(),
            resolved.includes,
            resolved.excludes,
            dup_err.error.message,
            missing_err.message,
        ),
        (
            false,
            1,
            vec!["**/*.rs".to_string()],
            vec!["**/target/**".to_string(), "**/gen/**".to_string()],
            "duplicate file set 'A'".to_string(),
            "unknown file set 'Missing'".to_string(),
        )
    );
}

#[test]
fn define_env_compile_rejects_disallowed_body_operations_and_wrong_arity() {
    // Arrange.
    let cases = [
        ("define f(x) = x contains (\"a\")", "'contains' cannot be used"),
        ("define f(x) = count(x, \"a\")", "'count' cannot be used"),
        ("define f() = count()", "'count' cannot be used"),
        ("define f() = sum(x)", "'sum' cannot be used"),
        (
            "define f(x) = all y in x by \",\" (true)",
            "'quantifier' cannot be used",
        ),
        ("define f(x) = item(x, \",\", 0)", "'item' cannot be used"),
        ("define f(x) = item_count(x, \",\")", "'item_count' cannot be used"),
        ("define f() = format(\"{x}\")", "'format' cannot be used"),
        (
            "define f(x) = resolve(x, matching S.F on (k), v)",
            "'resolve' cannot be used",
        ),
        ("define g(a) = a\ndefine f() = g()", "expects 1 argument(s), got 0"),
    ];

    // Act.
    let results: Vec<bool> = cases
        .iter()
        .map(|(src, expected)| {
            let parsed = parse_definition_file(src).expect("should parse");

            DefineEnv::compile(&parsed.defines).is_err_and(|err| err.error.message.contains(expected))
        })
        .collect();

    // Assert.
    assert!(results.iter().all(|&ok| ok));
}

#[test]
fn define_env_compile_detects_direct_and_indirect_recursion_cycles() {
    // Arrange.
    let direct = parse_definition_file("define a(x) = a(x)").expect("parse");
    let indirect = parse_definition_file("define a(x) = b(x)\ndefine b(x) = a(x)").expect("parse");

    // Act.
    let direct_err = DefineEnv::compile(&direct.defines).expect_err("direct cycle");
    let indirect_err = DefineEnv::compile(&indirect.defines).expect_err("indirect cycle");

    // Assert.
    assert!(direct_err.error.message.contains("a -> a") && indirect_err.error.message.contains("a -> b -> a"));
}
