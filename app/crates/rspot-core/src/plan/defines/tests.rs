// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Unit tests for `define` validation and hygienic expansion.
use super::DefineEnv;
use crate::{ErrorOrigin, ExprAst, Span, parse_definition_file};

#[test]
fn compile_forward_reference_and_nested_calls_expands_hygienically() {
    // Arrange.
    let source = r#"
define outer(x) = inner(x + 2)
define inner(x) = x + 1
source s from "*.s" {
  fact F per file {
    out = outer(y)
  }
}
"#;
    let parsed = parse_definition_file(source).unwrap();
    let env = DefineEnv::compile(&parsed.defines).unwrap();
    let call = &parsed.source.unwrap().fact_decls[0].computed[0].expr;

    // Act.
    let expanded = env.expand_expr(call).unwrap();

    // Assert.
    assert!(matches!(
        expanded,
        ExprAst::Concat(ref lhs, ref rhs)
            if matches!(lhs.as_ref(), ExprAst::Concat(a, b)
                if matches!(a.as_ref(), ExprAst::Capture { name, .. } if name == "y")
                    && matches!(b.as_ref(), ExprAst::Int(2)))
                && matches!(rhs.as_ref(), ExprAst::Int(1))
    ));
}

#[test]
fn compile_zero_arg_and_repeated_param_expands_all_occurrences() {
    // Arrange.
    let source = r#"
define sep() = "_"
define pair(x) = x + sep() + x
source s from "*.s" {
  fact F per file {
    out = pair(file.name)
  }
}
"#;
    let parsed = parse_definition_file(source).unwrap();
    let env = DefineEnv::compile(&parsed.defines).unwrap();
    let call = &parsed.source.unwrap().fact_decls[0].computed[0].expr;

    // Act.
    let expanded = env.expand_expr(call).unwrap();

    // Assert.
    assert!(matches!(
        expanded,
        ExprAst::Concat(ref lhs, ref rhs)
            if matches!(lhs.as_ref(), ExprAst::Concat(a, b)
                if matches!(a.as_ref(), ExprAst::Capture { name, .. } if name == "file.name")
                    && matches!(b.as_ref(), ExprAst::String(s) if s == "_"))
                && matches!(rhs.as_ref(), ExprAst::Capture { name, .. } if name == "file.name")
    ));
}

#[test]
fn compile_duplicate_definition_reports_second_name_span() {
    // Arrange.
    let source = "define f(x) = x\ndefine f(y) = y\n";
    let parsed = parse_definition_file(source).unwrap();

    // Act.
    let err = DefineEnv::compile(&parsed.defines).unwrap_err();

    // Assert.
    assert_eq!(err.origin, ErrorOrigin::Define(1));
    assert_eq!(err.error.message, "duplicate definition 'f'");
    assert_eq!(err.error.span.slice(source), "f");
}

#[test]
fn compile_builtin_function_name_reports_name_span() {
    // Arrange.
    let source = "define count(x) = x\n";
    let parsed = parse_definition_file(source).unwrap();

    // Act.
    let err = DefineEnv::compile(&parsed.defines).unwrap_err();

    // Assert.
    assert_eq!(
        err.error.message,
        "definition name 'count' conflicts with built-in function 'count'"
    );

    assert_eq!(err.error.span.slice(source), "count");
}

#[test]
fn compile_has_comment_builtin_name_reports_conflict() {
    // Arrange.
    let source = "define has_comment(x) = x\n";
    let parsed = parse_definition_file(source).unwrap();

    // Act.
    let err = DefineEnv::compile(&parsed.defines).unwrap_err();

    // Assert.
    assert_eq!(
        err.error.message,
        "definition name 'has_comment' conflicts with built-in function 'has_comment'"
    );
}

#[test]
fn compile_reserved_definition_name_reports_name_span() {
    for name in ["exists", "all", "any", "none", "in", "not", "true", "false"] {
        // Arrange.
        let source = format!("define {name}(x) = x\n");
        let parsed = parse_definition_file(&source).unwrap();

        // Act.
        let err = DefineEnv::compile(&parsed.defines).unwrap_err();

        // Assert.
        assert_eq!(err.error.message, format!("definition name '{name}' is reserved"));
        assert_eq!(err.error.span.slice(&source), name);
    }
}

#[test]
fn compile_reserved_parameter_name_reports_parameter_span() {
    for name in ["exists", "all", "any", "none", "in", "not", "true", "false"] {
        // Arrange.
        let source = format!("define f({name}) = {name}\n");
        let parsed = parse_definition_file(&source).unwrap();

        // Act.
        let err = DefineEnv::compile(&parsed.defines).unwrap_err();

        // Assert.
        assert_eq!(
            err.error.message,
            format!("parameter name '{name}' in definition 'f' is reserved")
        );

        assert_eq!(err.error.span.slice(&source), name);
    }
}

#[test]
fn compile_duplicate_parameter_reports_parameter_span() {
    // Arrange.
    let source = "define f(a, a) = a\n";
    let parsed = parse_definition_file(source).unwrap();

    // Act.
    let err = DefineEnv::compile(&parsed.defines).unwrap_err();

    // Assert.
    assert_eq!(err.error.message, "duplicate parameter 'a' in definition 'f'");
    assert_eq!(err.error.span, Span::new(12, 13));
}

#[test]
fn compile_unknown_name_in_body_reports_identifier_span() {
    // Arrange.
    let source = "define f(x) = missing\n";
    let parsed = parse_definition_file(source).unwrap();

    // Act.
    let err = DefineEnv::compile(&parsed.defines).unwrap_err();

    // Assert.
    assert_eq!(err.error.message, "unknown name 'missing' in definition 'f'");
    assert_eq!(err.error.span.slice(source), "missing");
}

#[test]
fn compile_dotted_field_in_body_is_rejected() {
    // Arrange.
    let source = "define f(x) = file.dir\n";
    let parsed = parse_definition_file(source).unwrap();

    // Act.
    let err = DefineEnv::compile(&parsed.defines).unwrap_err();

    // Assert.
    assert_eq!(err.error.message, "unknown name 'file.dir' in definition 'f'");
    assert_eq!(err.error.span.slice(source), "file.dir");
}

#[test]
fn compile_cross_fact_op_in_body_is_rejected() {
    // Arrange.
    let source = "define f() = exists matching A.B on (x)\n";
    let parsed = parse_definition_file(source).unwrap();

    // Act.
    let err = DefineEnv::compile(&parsed.defines).unwrap_err();

    // Assert.
    assert!(err.error.message.contains("cannot be used in a 'define' body"));
}

#[test]
fn compile_unknown_definition_in_body_reports_call_span() {
    // Arrange.
    let source = "define f(x) = nope(x)\n";
    let parsed = parse_definition_file(source).unwrap();

    // Act.
    let err = DefineEnv::compile(&parsed.defines).unwrap_err();

    // Assert.
    assert_eq!(err.error.message, "unknown definition 'nope'");
    assert_eq!(err.error.span.slice(source), "nope");
}

#[test]
fn compile_wrong_arity_in_body_reports_call_span() {
    // Arrange.
    let source = "define g(a, b) = a + b\ndefine f(x) = g(x)\n";
    let parsed = parse_definition_file(source).unwrap();

    // Act.
    let err = DefineEnv::compile(&parsed.defines).unwrap_err();

    // Assert.
    assert_eq!(err.origin, ErrorOrigin::Define(1));
    assert_eq!(err.error.message, "definition 'g' expects 2 argument(s), got 1");
    assert_eq!(err.error.span.slice(source), "g");
}

#[test]
fn compile_direct_recursion_reports_cycle_and_call_span() {
    // Arrange.
    let source = "define a(x) = a(x)\n";
    let parsed = parse_definition_file(source).unwrap();

    // Act.
    let err = DefineEnv::compile(&parsed.defines).unwrap_err();

    // Assert.
    assert_eq!(err.error.message, "recursive definition cycle: a -> a");
    assert_eq!(err.error.span, Span::new(14, 15));
}

#[test]
fn compile_indirect_recursion_reports_cycle_and_closing_call_span() {
    // Arrange.
    let source = "define a(x) = b(x)\ndefine b(x) = a(x)\n";
    let parsed = parse_definition_file(source).unwrap();

    // Act.
    let err = DefineEnv::compile(&parsed.defines).unwrap_err();

    // Assert.
    assert_eq!(err.origin, ErrorOrigin::Define(1));
    assert_eq!(err.error.message, "recursive definition cycle: a -> b -> a");
    assert_eq!(err.error.span.slice(source), "a");
}

#[test]
fn expand_expr_unknown_call_and_wrong_arity_report_call_span() {
    // Arrange.
    let source = r#"
define one(x) = x
source s from "*.s" {
  fact F per file {
    a = missing()
    b = one(file.name, "extra")
  }
}
"#;
    let parsed = parse_definition_file(source).unwrap();
    let env = DefineEnv::compile(&parsed.defines).unwrap();
    let computed = &parsed.source.unwrap().fact_decls[0].computed;

    // Act.
    let err_unknown = env.expand_expr(&computed[0].expr).unwrap_err();
    let err_arity = env.expand_expr(&computed[1].expr).unwrap_err();

    // Assert.
    assert_eq!(err_unknown.message, "unknown definition 'missing'");
    assert_eq!(err_unknown.span.slice(source), "missing");
    assert_eq!(err_arity.message, "definition 'one' expects 1 argument(s), got 2");
    assert_eq!(err_arity.span.slice(source), "one");
}

#[test]
fn expand_expr_preserves_argument_span_from_call_site() {
    // Arrange.
    let source = r#"
define clean(text) = text.lower()
source s from "*.s" {
  fact F per file {
    out = clean(bad_field)
  }
}
"#;
    let parsed = parse_definition_file(source).unwrap();
    let env = DefineEnv::compile(&parsed.defines).unwrap();
    let call = &parsed.source.unwrap().fact_decls[0].computed[0].expr;

    // Act.
    let expanded = env.expand_expr(call).unwrap();

    // Assert.
    assert!(matches!(
        expanded,
        ExprAst::Call { receiver, .. }

            if matches!(receiver.as_ref(), ExprAst::Capture { name, span }

                if name == "bad_field" && span.slice(source) == "bad_field")
    ));
}
