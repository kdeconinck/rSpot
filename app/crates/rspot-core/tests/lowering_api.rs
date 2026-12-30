// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! End-to-end characterization tests for lowering, message templates, and `group` / `derive` validation.
use std::collections::{BTreeMap, BTreeSet};

use rspot_core::{
    DefineEnv, Interner, MessageTemplate, Span, Value, lower_cross_fact_plan_located, lower_derived_rules_located,
    lower_derived_rules_located_with_defines, lower_group_rules_with_defines, lower_join_rules_with_defines,
    lower_query_rules_with_defines, lower_source_with_defines, parse_definition_file,
};

#[test]
fn message_template_compile_render_and_display_cover_escapes_and_chained_methods() {
    // Arrange.
    let allowed = BTreeSet::from(["name".to_string(), "count".to_string()]);
    let template = MessageTemplate::compile(
        "{{ {name.lower().replace(\".\", \"_\")} }} ({count})",
        &allowed,
        Span::new(0, 10),
    )
    .expect("template should compile");

    let values = BTreeMap::from([
        ("name".to_string(), Value::Str("Foo.Bar".to_string())),
        ("count".to_string(), Value::Int(3)),
    ]);

    // Act.
    let rendered = template.render_values(&values);
    let try_rendered = template.try_render_values(&values).expect("try_render should succeed");
    let names: Vec<&str> = template.placeholder_names().collect();
    let displayed = template.display_text();

    // Assert.
    assert_eq!(
        (rendered, try_rendered, names, displayed, template.parts().len()),
        (
            "{ foo_bar } (3)".to_string(),
            "{ foo_bar } (3)".to_string(),
            vec!["name", "count"],
            "{ foo_bar } ({count})".replace("foo_bar", "{name.lower().replace(\".\", \"_\")}"),
            5,
        )
    );
}

#[test]
fn message_template_compile_rejects_unmatched_closing_brace_and_unknown_placeholder() {
    // Arrange.
    let allowed = BTreeSet::from(["x".to_string()]);

    // Act.
    let unmatched = MessageTemplate::compile("bad }", &allowed, Span::new(0, 5))
        .expect_err("unmatched brace should fail")
        .message;

    let unknown = MessageTemplate::compile("bad {nope}", &allowed, Span::new(0, 10))
        .expect_err("unknown placeholder should fail")
        .message;

    // Assert.
    assert_eq!(
        (unmatched, unknown),
        (
            "unmatched '}' in message template; escape with '}}'".to_string(),
            "unknown placeholder '{nope}' in message template".to_string(),
        )
    );
}

#[test]
fn message_template_try_render_values_errors_on_unbound_and_non_string_receiver() {
    // Arrange.
    let allowed = BTreeSet::from(["x".to_string()]);
    let plain = MessageTemplate::compile("{x}", &allowed, Span::new(0, 3)).expect("compile");
    let method = MessageTemplate::compile("{x.lower()}", &allowed, Span::new(0, 11)).expect("compile");
    let empty = BTreeMap::new();
    let with_bool = BTreeMap::from([("x".to_string(), Value::Bool(true))]);

    // Act.
    let unbound = plain.try_render_values(&empty).expect_err("unbound should fail");
    let non_str = method
        .try_render_values(&with_bool)
        .expect_err("bool receiver should fail");

    let lenient = method.render_values(&with_bool);

    // Assert.
    assert!(
        unbound.contains("unbound placeholder '{x}'")
            && non_str.contains("string method receiver must be a string")
            && lenient == "true"
    );
}

#[test]
fn message_template_literal_and_render_from_captures_work() {
    // Arrange.
    let lit = MessageTemplate::literal("hello");
    let allowed = BTreeSet::from(["k".to_string()]);
    let tpl = MessageTemplate::compile("key={k}", &allowed, Span::new(0, 7)).expect("compile");
    let captures = BTreeMap::from([("k".to_string(), Span::new(0, 3))]);

    // Act.
    let out = (lit.display_text(), tpl.render(&captures, "abcdef"));

    // Assert.
    assert_eq!(out, ("hello".to_string(), "key=abc".to_string()));
}

#[test]
fn lower_group_rules_rejects_disallowed_expressions_and_unknown_sum_field() {
    // Arrange.
    let cases = [
        ("count(name, \"a\") > 0", "pattern 'count(target, pattern)'"),
        ("name contains (\"a\")", "'contains'"),
        ("all x in name by \",\" (x == \"a\")", "balanced-group quantifiers"),
        ("item(name, \",\", 0) == \"a\"", "'item(...)'"),
        ("item_count(name, \",\") > 0", "'item_count(...)'"),
        ("exists matching S.Item on (name)", "cross-fact expressions"),
        (
            "resolve(name, matching S.Item on (name), name) == \"a\"",
            "cross-fact expressions",
        ),
        ("sum(missing) > 0", "unknown field 'missing'"),
    ];

    // Act.
    let results: Vec<bool> = cases
        .iter()
        .map(|(expr, expected)| {
            let def = format!(
                r#"
source S from "*.s" {{
  fact Item match "item" name:ident
}}
error G group S.Item by (name) where {expr} message "m"
"#
            );

            let parsed = parse_definition_file(&def).expect("should parse");
            let mut interner = Interner::new();
            let plans: Vec<_> = parsed
                .all_sources()
                .map(|src| lower_source_with_defines(src, &DefineEnv::empty(), &mut interner).expect("source"))
                .collect();

            lower_group_rules_with_defines(&parsed.group_rules, &plans, &[], &DefineEnv::empty(), &mut interner)
                .is_err_and(|err| err.message.contains(expected))
        })
        .collect();

    // Assert.
    assert!(results.iter().all(|&ok| ok));
}

#[test]
fn lower_group_rules_accepts_complex_filter_and_cross_source_counts() {
    // Arrange.
    let def = r#"
define is_big(n) = n >= 2
source S from "*.s" {
  fact Item match "item" name:ident val:int
}
source T from "*.t" {
  fact Extra match "extra" name:ident
}
error G
  group S.Item by (name)
  where (is_big(count()) || count(T.Extra) > 0 || sum(val) - 1 > 0)
    && !(name.lower() in ("skip", "test"))
    && (name + "!") != ""
  message "Group {name}: {count()} / {count(T.Extra)} / {sum(val)}"
  why "Check {name}."
"#;
    let parsed = parse_definition_file(def).expect("should parse");
    let defines = DefineEnv::compile(&parsed.defines).expect("defines");
    let mut interner = Interner::new();
    let plans: Vec<_> = parsed
        .all_sources()
        .map(|src| lower_source_with_defines(src, &defines, &mut interner).expect("source"))
        .collect();

    // Act.
    let groups =
        lower_group_rules_with_defines(&parsed.group_rules, &plans, &[], &defines, &mut interner).expect("groups");

    // Assert.
    assert_eq!(
        (
            groups.len(),
            groups[0].counts.len(),
            groups[0].sums.len(),
            groups[0].why.is_some()
        ),
        (1, 1, 1, true)
    );
}

#[test]
fn lower_with_defines_and_located_errors_report_origin() {
    // Arrange.
    let def = r#"
define same(a, b) = a == b
source S from "*.s" {
  fact A match "a" k:ident
}
derive D.Out from S.A
  join S.A as a on (k == k)
  where same(k, "x")
error J
  forbid S.A matching S.A on (k)
  unless same(k, "ok")
  message "j"
error Q
  for each r in D.Out
  where same(r.k, "x")
  message "q"
"#;
    let parsed = parse_definition_file(def).expect("should parse");
    let defines = DefineEnv::compile(&parsed.defines).expect("defines");
    let mut interner = Interner::new();
    let plans: Vec<_> = parsed
        .all_sources()
        .map(|src| lower_source_with_defines(src, &defines, &mut interner).expect("source"))
        .collect();

    // Act.
    let (derives, _origin) =
        lower_derived_rules_located_with_defines(&parsed.derive_rules, &plans, &defines, &mut interner)
            .expect("derives");

    let cross = lower_cross_fact_plan_located(&plans, &derives, &interner).expect("cross");
    let joins =
        lower_join_rules_with_defines(&parsed.join_rules, &plans, &derives, &defines, &mut interner).expect("joins");
    let queries = lower_query_rules_with_defines(&parsed.query_rules, &plans, &derives, &defines, &mut interner)
        .expect("queries");

    // Assert.
    assert_eq!(
        (derives.len(), cross.is_empty(), joins.len(), queries.len()),
        (1, false, 1, 1)
    );
}

#[test]
fn lower_derived_rules_located_reports_derive_origin_on_unknown_source() {
    // Arrange.
    let def = r#"
source S from "*.s" {
  fact A match "a" k:ident
}
derive D.Out from Missing.Fact
  join S.A as a on (k == k)
"#;
    let parsed = parse_definition_file(def).expect("should parse");
    let mut interner = Interner::new();
    let plans: Vec<_> = parsed
        .all_sources()
        .map(|src| lower_source_with_defines(src, &DefineEnv::empty(), &mut interner).expect("source"))
        .collect();

    // Act.
    let err = lower_derived_rules_located(&parsed.derive_rules, &plans, &mut interner).expect_err("should fail");

    // Assert.
    assert_eq!(err.origin, rspot_core::ErrorOrigin::Derive(0));
}

#[test]
fn source_plan_fact_rule_and_unique_rule_check_path_and_dir_exclusions() {
    // Arrange.
    let def = r#"
source S from "src/**/*.rs" excluding "src/gen/**" {
  fact Item match "item" name:ident
  error R_FACT for each i in Item excluding "**/skip/**" message "m"
  error R_UNIQ unique Item by (name) excluding "**/skip/**" message "m"
}
"#;
    let parsed = parse_definition_file(def).expect("should parse");
    let mut interner = Interner::new();
    let plan = lower_source_with_defines(
        parsed.source.as_ref().expect("source"),
        &DefineEnv::empty(),
        &mut interner,
    )
    .expect("lower");

    // Act.
    let results = [
        plan.may_match_dir("src/core"),
        plan.may_match_dir("src/gen/sub"),
        plan.fact_rules[0].is_excluded("src/skip/a.rs"),
        plan.fact_rules[0].is_excluded("src/ok/a.rs"),
        plan.unique_rules[0].is_excluded("src/skip/a.rs"),
        plan.unique_rules[0].is_excluded("src/ok/a.rs"),
    ];

    // Assert.
    assert_eq!(results, [true, false, true, false, true, false]);
}

#[test]
fn token_expr_matches_char_and_prefix_covering_all_combinators() {
    // Arrange.
    use rspot_core::TokenExpr;
    let char_expr = TokenExpr::Char('a');
    let range_expr = TokenExpr::Range { start: '0', end: '9' };
    let lit_expr = TokenExpr::Literal("ab".to_string());
    let alt_expr = TokenExpr::Alt(vec![char_expr.clone(), range_expr.clone()]);
    let neg_expr = TokenExpr::Negated(Box::new(alt_expr.clone()));
    let empty_seq = TokenExpr::Seq(vec![]);
    let zero_or_more_empty = TokenExpr::ZeroOrMore(Box::new(TokenExpr::Optional(Box::new(lit_expr.clone()))));
    let one_or_more = TokenExpr::OneOrMore(Box::new(range_expr.clone()));

    // Act.
    let char_checks = [
        char_expr.matches_char('a'),
        range_expr.matches_char('5'),
        alt_expr.matches_char('7'),
        neg_expr.matches_char('z'),
        neg_expr.matches_char('a'),
        lit_expr.matches_char('a'),
    ];
    let prefix_checks = [
        empty_seq.match_prefix("xyz"),
        zero_or_more_empty.match_prefix("abab!"),
        one_or_more.match_prefix("123x"),
        one_or_more.match_prefix("x"),
        lit_expr.match_prefix("abc"),
    ];

    // Assert.
    assert_eq!(char_checks, [true, true, true, true, false, false]);
    assert_eq!(prefix_checks, [Some(0), Some(4), Some(3), None, Some(2)]);
}

#[test]
fn message_template_compile_rejects_malformed_placeholders_and_method_calls() {
    // Arrange.
    let allowed = BTreeSet::from(["name".to_string()]);
    let cases = [
        ("{}", "empty placeholder '{}'"),
        ("{name", "unterminated '{'"),
        ("{name.lower().tail}", "invalid method call '.tail'"),
        ("{name.lower(}", "unterminated method call '.lower('"),
        ("{name.nope()}", "unknown string helper '.nope()'"),
        ("{name.startsWith()}", "'.startsWith()' takes 1 argument(s), got 0"),
        ("{name.startsWith(bad)}", "must be a quoted string or an integer"),
    ];

    // Act.
    let results: Vec<bool> = cases
        .iter()
        .map(|(tpl, expected)| {
            MessageTemplate::compile(tpl, &allowed, Span::new(0, tpl.len() as u32))
                .is_err_and(|err| err.message.contains(expected))
        })
        .collect();

    // Assert.
    assert!(results.iter().all(|&ok| ok));
}

#[test]
fn message_template_with_integer_method_arg_renders_and_displays() {
    // Arrange.
    let allowed = BTreeSet::from(["path".to_string()]);
    let tpl = MessageTemplate::compile("{path.part(\"/\", 1)}", &allowed, Span::new(0, 19)).expect("compile");
    let values = BTreeMap::from([("path".to_string(), Value::Str("a/b/c".to_string()))]);

    // Act.
    let actual = (tpl.render_values(&values), tpl.display_text());

    // Assert.
    assert_eq!(actual, ("b".to_string(), "{path.part(\"/\", 1)}".to_string()));
}

#[test]
fn message_template_indent_prefixes_non_empty_lines_and_preserves_blank_lines() {
    // Arrange.
    let allowed = BTreeSet::from(["text".to_string()]);
    let tpl = MessageTemplate::compile("{text.indent(\"    \")}", &allowed, Span::new(0, 20)).expect("compile");
    let values = BTreeMap::from([("text".to_string(), Value::Str("a\n\nb\n  \nc".to_string()))]);

    // Act.
    let actual = tpl.render_values(&values);

    // Assert.
    assert_eq!(actual, "    a\n\n    b\n  \n    c".to_string());
}

#[test]
fn message_template_indent_preserves_crlf_and_mixed_tabs_and_spaces() {
    // Arrange.
    let allowed = BTreeSet::from(["text".to_string()]);
    let tpl = MessageTemplate::compile("{text.indent(\"\t  \")}", &allowed, Span::new(0, 19)).expect("compile");
    let values = BTreeMap::from([("text".to_string(), Value::Str("a\r\n\r\nb".to_string()))]);

    // Act.
    let actual = tpl.render_values(&values);

    // Assert.
    assert_eq!(actual, "\t  a\r\n\r\n\t  b".to_string());
}

#[test]
fn message_template_indent_with_next_indent_matches_line_below() {
    // Arrange.
    let source = "a\n\nb\n{\n\t  next\n}";
    let captures = BTreeMap::from([
        ("usings".to_string(), Span::new(0, 4)),
        ("block".to_string(), Span::new(0, 6)),
    ]);
    let allowed: BTreeSet<String> = captures.keys().cloned().collect();
    let tpl = MessageTemplate::compile("{usings.indent(next_indent(block))}", &allowed, Span::new(0, 35))
        .expect("compile");

    // Act.
    let actual = tpl.render(&captures, source);

    // Assert.
    assert_eq!(actual, "\t  a\n\n\t  b".to_string());
}

#[test]
fn message_template_next_indent_uses_fallback_when_no_line_follows() {
    // Arrange.
    let source = "a\n{\n\n";
    let captures = BTreeMap::from([
        ("usings".to_string(), Span::new(0, 1)),
        ("block".to_string(), Span::new(0, 3)),
    ]);
    let allowed: BTreeSet<String> = captures.keys().cloned().collect();
    let tpl = MessageTemplate::compile("{usings.indent(next_indent(block, \"  \"))}", &allowed, Span::new(0, 41))
        .expect("compile");

    // Act.
    let actual = tpl.render(&captures, source);

    // Assert.
    assert_eq!(actual, "  a".to_string());
}

#[test]
fn message_template_next_indent_skips_blank_lines_below() {
    // Arrange.
    let source = "a\n{\n\n   \n  next\n}";
    let captures = BTreeMap::from([
        ("usings".to_string(), Span::new(0, 1)),
        ("block".to_string(), Span::new(0, 3)),
    ]);
    let allowed: BTreeSet<String> = captures.keys().cloned().collect();
    let tpl = MessageTemplate::compile("{usings.indent(next_indent(block))}", &allowed, Span::new(0, 35))
        .expect("compile");

    // Act.
    let actual = tpl.render(&captures, source);

    // Assert.
    assert_eq!(actual, "  a".to_string());
}

#[test]
fn message_template_next_indent_displays_cleanly_with_and_without_fallback() {
    // Arrange.
    let allowed = BTreeSet::from(["usings".to_string(), "block".to_string()]);
    let plain = MessageTemplate::compile("{usings.indent(next_indent(block))}", &allowed, Span::new(0, 35))
        .expect("compile");
    let with_fallback = MessageTemplate::compile(
        "{usings.indent(next_indent(block, \"  \"))}",
        &allowed,
        Span::new(0, 41),
    )
    .expect("compile");

    // Act.
    let actual = (plain.display_text(), with_fallback.display_text());

    // Assert.
    assert_eq!(
        actual,
        (
            "{usings.indent(next_indent(block))}".to_string(),
            "{usings.indent(next_indent(block, \"  \"))}".to_string(),
        )
    );
}

#[test]
fn message_template_next_indent_rejects_unknown_capture_and_invalid_args() {
    // Arrange.
    let allowed = BTreeSet::from(["usings".to_string(), "block".to_string()]);
    let cases = [
        ("{usings.indent(next_indent(missing))}", "unknown capture 'missing'"),
        ("{usings.indent(next_indent())}", "takes 1 or 2 argument(s), got 0"),
        (
            "{usings.indent(next_indent(block, \"a\", \"b\"))}",
            "takes 1 or 2 argument(s), got 3",
        ),
        (
            "{usings.indent(next_indent(block, 4))}",
            "must be a quoted string",
        ),
    ];

    // Act.
    let results: Vec<bool> = cases
        .iter()
        .map(|(tpl, expected)| {
            MessageTemplate::compile(tpl, &allowed, Span::new(0, tpl.len() as u32))
                .is_err_and(|err| err.message.contains(expected))
        })
        .collect();

    // Assert.
    assert!(results.iter().all(|&ok| ok));
}

#[test]
fn message_template_try_render_values_errors_on_next_indent_without_captures() {
    // Arrange.
    let allowed = BTreeSet::from(["usings".to_string(), "block".to_string()]);
    let tpl = MessageTemplate::compile("{usings.indent(next_indent(block))}", &allowed, Span::new(0, 35))
        .expect("compile");
    let values = BTreeMap::from([("usings".to_string(), Value::Str("a".to_string()))]);

    // Act.
    let err = tpl.try_render_values(&values).unwrap_err();

    // Assert.
    assert!(err.contains("next_indent requires a rule capture context"));
}

#[test]
fn message_template_line_indent_renders_leading_whitespace_of_capture_line() {
    // Arrange.
    let source = "{\n\t  first;\n    second;\n}";
    let captures = BTreeMap::from([
        ("first".to_string(), Span::new(5, 11)),
        ("second".to_string(), Span::new(16, 23)),
    ]);
    let allowed: BTreeSet<String> = captures.keys().cloned().collect();
    let tpl = MessageTemplate::compile("{second}\n\n{line_indent(first)}{first}", &allowed, Span::new(0, 37))
        .expect("compile");

    // Act.
    let actual = tpl.render(&captures, source);

    // Assert.
    assert_eq!(actual, "second;\n\n\t  first;".to_string());
}

#[test]
fn message_template_line_indent_displays_and_rejects_unknown_capture() {
    // Arrange.
    let allowed = BTreeSet::from(["first".to_string()]);
    let valid = MessageTemplate::compile("{line_indent(first)}", &allowed, Span::new(0, 20)).expect("compile");

    // Act.
    let err = MessageTemplate::compile("{line_indent(missing)}", &allowed, Span::new(0, 22)).unwrap_err();

    // Assert.
    assert_eq!(valid.display_text(), "{line_indent(first)}");
    assert!(err.message.contains("unknown capture 'missing'"));
}

#[test]
fn message_template_try_render_values_errors_on_line_indent_without_captures() {
    // Arrange.
    let allowed = BTreeSet::from(["first".to_string()]);
    let tpl = MessageTemplate::compile("{line_indent(first)}", &allowed, Span::new(0, 20)).expect("compile");
    let values = BTreeMap::from([("first".to_string(), Value::Str("a".to_string()))]);

    // Act.
    let err = tpl.try_render_values(&values).unwrap_err();

    // Assert.
    assert!(err.contains("line_indent requires a rule capture context"));
}

#[test]
fn lower_derived_rules_rejects_alias_key_field_and_union_mismatches() {
    // Arrange.
    let cases = [
        (
            "source S from \"*.s\" { fact A match \"a\" k:ident }\n\
             derive D.Out from S.A join S.A as file on (k == k)",
            "derive alias 'file' conflicts",
        ),
        (
            "source S from \"*.s\" { fact A match \"a\" k:ident }\n\
             derive D.Out from S.A join S.A as x on (nope == k)",
            "unknown join key 'nope'",
        ),
        (
            "source S from \"*.s\" { fact A match \"a\" k:ident }\n\
             derive D.Out from S.A join S.A as x on (k == nope)",
            "unknown join key 'nope'",
        ),
        (
            "source S from \"*.s\" { fact A match \"a\" k:ident }\n\
             derive D.Out from S.A join S.A as x on (k == k) { k = \"dup\" }",
            "duplicate field 'k'",
        ),
        (
            "source S from \"*.s\" { fact A match \"a\" k:ident depth:int }\n\
             derive D.Out from S.A transitive on (k == k)",
            "field 'depth' collides",
        ),
        (
            "source S from \"*.s\" { fact A match \"a\" k:ident a:int\n  fact B match \"b\" k:ident b:int }\n\
             derive D.Out from S.A union S.B",
            "does not match fields",
        ),
    ];

    // Act.
    let results: Vec<bool> = cases
        .iter()
        .map(|(def, expected)| {
            let parsed = parse_definition_file(def).expect("should parse");
            let mut interner = Interner::new();
            let plans: Vec<_> = parsed
                .all_sources()
                .map(|src| lower_source_with_defines(src, &DefineEnv::empty(), &mut interner).expect("source"))
                .collect();
            lower_derived_rules_located(&parsed.derive_rules, &plans, &mut interner)
                .is_err_and(|err| err.error.message.contains(expected))
        })
        .collect();

    // Assert.
    assert!(results.iter().all(|&ok| ok));
}

#[test]
fn lower_cross_fact_plan_rejects_unknown_lookup_sum_and_resolve_fields() {
    // Arrange.
    let cases = [
        (
            "source S from \"*.s\" { fact A match \"a\" k:ident { x = sum(matching S.B on (k), bad) }\n\
             fact B match \"b\" k:ident v:int }",
            "unknown field 'bad'",
        ),
        (
            "source S from \"*.s\" { fact A match \"a\" k:ident { x = lookup(matching S.B on (k), bad) }\n\
             fact B match \"b\" k:ident v:int }",
            "unknown field 'bad'",
        ),
        (
            "source S from \"*.s\" { fact A match \"a\" k:ident { x = resolve(k, matching S.B on (bad), v) }\n\
             fact B match \"b\" k:ident v:int }",
            "unknown join key 'bad'",
        ),
        (
            "source S from \"*.s\" { fact A match \"a\" k:ident { x = resolve(k, matching S.B on (k), bad) }\n\
             fact B match \"b\" k:ident v:int }",
            "unknown field 'bad'",
        ),
        (
            "source S from \"*.s\" { fact A match \"a\" k:ident { x = count(matching S.B on (k == bad)) }\n\
             fact B match \"b\" k:ident v:int }",
            "unknown join key 'bad'",
        ),
    ];

    // Act.
    let results: Vec<bool> = cases
        .iter()
        .map(|(def, expected)| {
            let parsed = parse_definition_file(def).expect("should parse");
            let mut interner = Interner::new();
            let plans: Vec<_> = parsed
                .all_sources()
                .map(|src| lower_source_with_defines(src, &DefineEnv::empty(), &mut interner).expect("source"))
                .collect();
            lower_cross_fact_plan_located(&plans, &[], &interner).is_err_and(|err| err.error.message.contains(expected))
        })
        .collect();

    // Assert.
    assert!(results.iter().all(|&ok| ok));
}

#[test]
fn lower_cross_fact_plan_collects_expr_fact_refs_for_union_and_resolve() {
    // Arrange.
    use rspot_core::collect_expr_fact_refs;
    use std::collections::HashSet;
    let def = r#"
source S from "*.s" {
  fact A match "a" k:ident {
    msg = format("{k}")
    resolved = resolve(k, matching S.B on (k), v)
  }
  fact B match "b" k:ident v:int
}
derive D.U from S.A union S.A
  where resolve(k, matching S.B on (k), v) != ""
"#;
    let parsed = parse_definition_file(def).expect("should parse");
    let mut interner = Interner::new();
    let plans: Vec<_> = parsed
        .all_sources()
        .map(|src| lower_source_with_defines(src, &DefineEnv::empty(), &mut interner).expect("source"))
        .collect();
    let (derives, _) = lower_derived_rules_located(&parsed.derive_rules, &plans, &mut interner).expect("derives");
    let mut refs = HashSet::new();

    // Act.
    let cross = lower_cross_fact_plan_located(&plans, &derives, &interner).expect("cross plan");
    collect_expr_fact_refs(&plans[0].facts[0].deferred_computed[0].expr, &mut refs);

    // Assert.
    assert!(!cross.is_empty() && refs.contains(&("S".to_string(), "B".to_string())));
}

#[test]
fn lower_source_rejects_unresolved_file_set_duplicate_fact_and_cross_fact_in_forbid() {
    // Arrange.
    let cases = [
        (
            "source S from Unresolved { warn R forbid \"x\" message \"m\" }",
            "unknown file set 'Unresolved'",
        ),
        (
            "source S from \"*.s\" { fact A match \"a\" k:ident\n  fact A match \"b\" k:ident }",
            "duplicate fact 'A'",
        ),
        (
            concat!(
                "source S from \"*.s\" { fact A match \"a\" k:ident\n",
                "  warn R forbid \"x\" k:ident where exists matching S.A on (k) message \"m\" }",
            ),
            "cannot be used in a 'forbid' rule",
        ),
    ];

    // Act.
    let results: Vec<bool> = cases
        .iter()
        .map(|(def, expected)| {
            let parsed = parse_definition_file(def).expect("should parse");
            let mut interner = Interner::new();
            lower_source_with_defines(
                parsed.source.as_ref().expect("source"),
                &DefineEnv::empty(),
                &mut interner,
            )
            .is_err_and(|err| err.message.contains(expected))
        })
        .collect();

    // Assert.
    assert!(results.iter().all(|&ok| ok));
}

#[test]
fn where_expr_eval_and_matches_cover_errors_and_arithmetic_branches() {
    // Arrange.
    use rspot_core::WhereExpr;
    let empty_caps = BTreeMap::new();
    let exprs = [
        WhereExpr::Capture("missing".to_string())
            .eval(&empty_caps, "")
            .expect_err("unbound"),
        WhereExpr::Call {
            receiver: Box::new(WhereExpr::Bool(true)),
            method: rspot_core::StringMethod::Lower,
            args: vec![],
        }
        .eval(&empty_caps, "")
        .expect_err("non-string receiver"),
        WhereExpr::Concat(Box::new(WhereExpr::Bool(true)), Box::new(WhereExpr::Int(1)))
            .eval(&empty_caps, "")
            .expect_err("bad concat"),
        WhereExpr::Sub(
            Box::new(WhereExpr::String("a".to_string())),
            Box::new(WhereExpr::Int(1)),
        )
        .eval(&empty_caps, "")
        .expect_err("bad sub"),
        WhereExpr::Item {
            target: "t".to_string(),
            separator: ",".to_string(),
            index: Box::new(WhereExpr::Bool(false)),
        }
        .eval(&BTreeMap::from([("t".to_string(), Span::new(0, 3))]), "a,b")
        .expect_err("non-int item index"),
    ];
    let ok_bool = WhereExpr::And(
        Box::new(WhereExpr::Bool(false)),
        Box::new(WhereExpr::Capture("x".to_string())),
    )
    .matches(&empty_caps, "");
    let ok_or = WhereExpr::Or(
        Box::new(WhereExpr::Bool(true)),
        Box::new(WhereExpr::Capture("x".to_string())),
    )
    .matches(&empty_caps, "");

    // Assert.
    assert!(
        exprs[0].contains("unbound capture")
            && exprs[1].contains("must be a string")
            && exprs[2].contains("cannot apply '+'")
            && exprs[3].contains("cannot apply '-'")
            && exprs[4].contains("integer index")
            && !ok_bool
            && ok_or
    );
}

#[test]
fn lower_query_rules_rejects_all_scoped_pattern_and_group_ops() {
    // Arrange.
    let cases = [
        ("r.k contains (\"a\")", "'contains'"),
        ("count(r.k, \"a\") > 0", "pattern 'count(target, pattern)'"),
        ("sum(r.k) > 0", "group 'sum(field)'"),
        ("count() > 0", "group 'count()'"),
        ("all x in r.k by \",\" (true)", "balanced-group quantifiers"),
        ("item(r.k, \",\", 0) == \"a\"", "'item(...)'"),
        ("item_count(r.k, \",\") > 0", "'item_count(...)'"),
    ];

    // Act.
    let results: Vec<bool> = cases
        .iter()
        .map(|(expr, expected)| {
            let def = format!(
                "source S from \"*.s\" {{ fact A match \"a\" k:ident }}\n\
                 error Q for each r in S.A where {expr} message \"m\""
            );
            let parsed = parse_definition_file(&def).expect("should parse");
            let mut interner = Interner::new();
            let plans: Vec<_> = parsed
                .all_sources()
                .map(|src| lower_source_with_defines(src, &DefineEnv::empty(), &mut interner).expect("source"))
                .collect();
            lower_query_rules_with_defines(&parsed.query_rules, &plans, &[], &DefineEnv::empty(), &mut interner)
                .is_err_and(|err| err.message.contains(expected))
        })
        .collect();

    // Assert.
    assert!(results.iter().all(|&ok| ok));
}

#[test]
fn lower_query_rules_accepts_nested_valid_expressions_and_why_template() {
    // Arrange.
    let def = r#"
source S from "*.s" {
  fact A match "a" k:ident n:int
}
error Q
  for each r in S.A
  where !(r.k in ("x", "y")) && (r.k.lower() + "!" != "") && (r.n - 1 >= 0 || r.k == "z")
  message "bad {r.k}"
  why "check {r.k}"
"#;
    let parsed = parse_definition_file(def).expect("should parse");
    let mut interner = Interner::new();
    let plans: Vec<_> = parsed
        .all_sources()
        .map(|src| lower_source_with_defines(src, &DefineEnv::empty(), &mut interner).expect("source"))
        .collect();

    // Act.
    let queries = lower_query_rules_with_defines(&parsed.query_rules, &plans, &[], &DefineEnv::empty(), &mut interner)
        .expect("queries should lower");

    // Assert.
    assert_eq!((queries.len(), queries[0].why.is_some()), (1, true));
}

#[test]
fn where_expr_eval_covers_concat_sub_item_and_quantify_variants() {
    // Arrange.
    use rspot_core::{QuantifierKind, WhereExpr};
    let caps = BTreeMap::from([("t".to_string(), Span::new(0, 5))]);
    let text = "a,b,c";

    // Act.
    let results = (
        WhereExpr::Concat(Box::new(WhereExpr::Int(2)), Box::new(WhereExpr::Int(3)))
            .eval(&caps, text)
            .expect("int add"),
        WhereExpr::Sub(Box::new(WhereExpr::Int(9)), Box::new(WhereExpr::Int(4)))
            .eval(&caps, text)
            .expect("int sub"),
        WhereExpr::Item {
            target: "t".to_string(),
            separator: ",".to_string(),
            index: Box::new(WhereExpr::Int(-1)),
        }
        .eval(&caps, text)
        .expect("neg item"),
        WhereExpr::Item {
            target: "t".to_string(),
            separator: ",".to_string(),
            index: Box::new(WhereExpr::Int(99)),
        }
        .eval(&caps, text)
        .expect("oob item"),
        WhereExpr::ItemCount {
            target: "t".to_string(),
            separator: ",".to_string(),
        }
        .eval(&caps, text)
        .expect("item count"),
        WhereExpr::Quantify {
            kind: QuantifierKind::None,
            var: "x".to_string(),
            target: "t".to_string(),
            separator: ",".to_string(),
            predicate: Box::new(WhereExpr::Bool(false)),
        }
        .eval(&caps, text)
        .expect("none"),
    );

    // Assert.
    assert_eq!(
        results,
        (
            Value::Int(5),
            Value::Int(5),
            Value::Str("c".to_string()),
            Value::Str(String::new()),
            Value::Int(3),
            Value::Bool(true),
        )
    );
}
