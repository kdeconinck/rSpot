// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Integration tests for diagnostic autofix emission, edit application, and cycle-safe convergence.
use rspot_core::{
    FixOptions, FixStatus, Interner, SourcePlan, SourceTable, Span, TextEdit, apply_edits, apply_fixes_to_source,
    apply_fixes_to_source_with, evaluate_source, lower_source, parse_definition,
};

fn compile(definition: &str) -> (SourcePlan, Interner) {
    let ast = parse_definition(definition).unwrap();
    let mut interner = Interner::new();
    let plan = lower_source(&ast, &mut interner).unwrap();
    (plan, interner)
}

#[test]
fn evaluate_source_fix_replace_diagnostic_span_emits_text_edit() {
    // Arrange.
    let (plan, _) = compile(
        r#"
source s from "*.s" {
  warn USE_GET forbid "Get" message "Use MapGet." fix "MapGet"
}
"#,
    );

    let mut table = SourceTable::new();
    let id = table.add("a.s", "app.Get()");

    // Act.
    let diags = evaluate_source(&plan, table.get(id)).unwrap();
    let fix = diags[0].fix.as_ref().unwrap();

    // Assert.
    assert_eq!(fix.span, Span::new(4, 7));
    assert_eq!(fix.replacement, "MapGet");
}

#[test]
fn evaluate_source_fix_with_report_targets_reported_span() {
    // Arrange.
    let (plan, _) = compile(
        r#"
source s from "*.s" {
  warn USE_MAP_GET
    forbid "app" "." verb:ident
    where verb == "Get"
    report verb
    message "Use MapGet."
    fix "MapGet"
}
"#,
    );

    let mut table = SourceTable::new();
    let id = table.add("a.s", "app.Get()");

    // Act.
    let diags = evaluate_source(&plan, table.get(id)).unwrap();
    let fix = diags[0].fix.as_ref().unwrap();

    // Assert.
    assert_eq!(fix.span, Span::new(4, 7));
    assert_eq!(fix.replacement, "MapGet");
}

#[test]
fn evaluate_source_fix_named_capture_overrides_report_span() {
    // Arrange.
    let (plan, _) = compile(
        r#"
source s from "*.s" {
  warn LOWER_VERB
    forbid verb:ident path:str
    where verb != verb.lower()
    report path
    message "Lower verb."
    fix verb with "{verb.lower()}"
}
"#,
    );

    let mut table = SourceTable::new();
    let id = table.add("a.s", "GET \"/health\"");

    // Act.
    let diags = evaluate_source(&plan, table.get(id)).unwrap();
    let fix = diags[0].fix.as_ref().unwrap();

    // Assert.
    assert_eq!(diags[0].location.unwrap().span, Span::new(4, 13));
    assert_eq!(fix.span, Span::new(0, 3));
    assert_eq!(fix.replacement, "get");
}

#[test]
fn evaluate_source_fix_before_and_after_emit_zero_width_edits() {
    // Arrange.
    let (plan, _) = compile(
        r#"
source s from "*.s" {
  info PAD_BEFORE forbid w:"x" message "m" fix before w "("
  info PAD_AFTER forbid w:"y" message "m" fix after w ")"
}
"#,
    );

    let mut table = SourceTable::new();
    let id = table.add("a.s", "x y");

    // Act.
    let diags = evaluate_source(&plan, table.get(id)).unwrap();

    // Assert.
    assert_eq!(
        diags[0].fix,
        Some(TextEdit {
            span: Span::new(0, 0),
            replacement: "(".to_string(),
        })
    );

    assert_eq!(
        diags[1].fix,
        Some(TextEdit {
            span: Span::new(3, 3),
            replacement: ")".to_string(),
        })
    );
}

#[test]
fn evaluate_source_fix_delete_capture_emits_empty_replacement() {
    // Arrange.
    let (plan, _) = compile(
        r#"
source s from "*.s" {
  warn DROP_SEMI forbid ident semi:";" message "m" fix delete semi
}
"#,
    );

    let mut table = SourceTable::new();
    let id = table.add("a.s", "done;");

    // Act.
    let diags = evaluate_source(&plan, table.get(id)).unwrap();

    // Assert.
    assert_eq!(
        diags[0].fix,
        Some(TextEdit {
            span: Span::new(4, 5),
            replacement: String::new(),
        })
    );
}

#[test]
fn apply_edits_disjoint_edits_applies_all_in_order() {
    // Arrange.
    let source = "foo bar";
    let edits = [
        TextEdit {
            span: Span::new(4, 7),
            replacement: "baz".to_string(),
        },
        TextEdit {
            span: Span::new(0, 3),
            replacement: "qux".to_string(),
        },
    ];

    // Act.
    let result = apply_edits(source, &edits);

    // Assert.
    assert_eq!(result.content, "qux baz");
    assert_eq!(result.applied, 2);
    assert_eq!(result.conflicts, 0);
}

#[test]
fn apply_edits_overlapping_edits_skips_conflict() {
    // Arrange.
    let source = "abcdef";
    let edits = [
        TextEdit {
            span: Span::new(0, 4),
            replacement: "X".to_string(),
        },
        TextEdit {
            span: Span::new(2, 6),
            replacement: "Y".to_string(),
        },
    ];

    // Act.
    let result = apply_edits(source, &edits);

    // Assert.
    assert_eq!(result.content, "Xef");
    assert_eq!(result.applied, 1);
    assert_eq!(result.conflicts, 1);
}

#[test]
fn apply_edits_identical_zero_width_insertions_reports_conflict() {
    // Arrange.
    let source = "ab";
    let edits = [
        TextEdit {
            span: Span::new(1, 1),
            replacement: "1".to_string(),
        },
        TextEdit {
            span: Span::new(1, 1),
            replacement: "2".to_string(),
        },
    ];

    // Act.
    let result = apply_edits(source, &edits);

    // Assert.
    assert_eq!(result.content, "a1b");
    assert_eq!(result.applied, 1);
    assert_eq!(result.conflicts, 1);
}

#[test]
fn apply_edits_adjacent_replace_and_insert_applies_both() {
    // Arrange.
    let source = "ab";
    let edits = [
        TextEdit {
            span: Span::new(0, 1),
            replacement: "X".to_string(),
        },
        TextEdit {
            span: Span::new(1, 1),
            replacement: "!".to_string(),
        },
    ];

    // Act.
    let result = apply_edits(source, &edits);

    // Assert.
    assert_eq!(result.content, "X!b");
    assert_eq!(result.applied, 2);
    assert_eq!(result.conflicts, 0);
}

#[test]
fn apply_fixes_to_source_converges_across_multiple_passes() {
    // Arrange.
    let (plan, interner) = compile(
        r#"
source s from "*.s" {
  warn STEP_ONE forbid "a" message "m" fix "b"
  warn STEP_TWO forbid "b" message "m" fix "c"
}
"#,
    );

    // Act.
    let outcome = apply_fixes_to_source(&plan, "a.s", "a", &interner, FixOptions::default()).unwrap();

    // Assert.
    assert_eq!(outcome.content, "c");
    assert!(outcome.changed);
    assert_eq!(outcome.applied_count, 2);
    assert_eq!(outcome.status, FixStatus::Converged);
}

#[test]
fn apply_fixes_to_source_detects_cycle_and_rolls_back_content() {
    // Arrange.
    let (plan, interner) = compile(
        r#"
source s from "*.s" {
  warn A_TO_B forbid "a" message "m" fix "b"
  warn B_TO_A forbid "b" message "m" fix "a"
}
"#,
    );

    // Act.
    let outcome = apply_fixes_to_source(&plan, "a.s", "a", &interner, FixOptions::default()).unwrap();

    // Assert.
    assert_eq!(outcome.content, "a");
    assert!(!outcome.changed);
    assert_eq!(outcome.applied_count, 0);
    assert!(matches!(outcome.status, FixStatus::CycleDetected { rules } if rules.len() == 2));
}

#[test]
fn apply_fixes_to_source_respects_inline_suppression() {
    // Arrange.
    let (plan, interner) = compile(
        r#"
source s from "*.s" {
  ignore comments "//"
  warn USE_NEW forbid "old" message "m" fix "new"
}
"#,
    );
    let source = "// spot:ignore USE_NEW\nold\nold\n";

    // Act.
    let outcome = apply_fixes_to_source(&plan, "a.s", source, &interner, FixOptions::default()).unwrap();

    // Assert.
    assert_eq!(outcome.content, "// spot:ignore USE_NEW\nold\nnew\n");
    assert_eq!(outcome.applied_count, 1);
}

#[test]
fn apply_fixes_to_source_ignores_noop_replacement() {
    // Arrange.
    let (plan, interner) = compile(
        r#"
source s from "*.s" {
  warn KEEP_SAME forbid tok:"same" message "m" fix "{tok}"
}
"#,
    );

    // Act.
    let outcome = apply_fixes_to_source(&plan, "a.s", "same", &interner, FixOptions::default()).unwrap();

    // Assert.
    assert_eq!(outcome.content, "same");
    assert!(!outcome.changed);
    assert_eq!(outcome.applied_count, 0);
    assert_eq!(outcome.status, FixStatus::Converged);
}

#[test]
fn apply_fixes_to_source_hits_max_passes_when_edits_keep_growing() {
    // Arrange.
    let (plan, interner) = compile(
        r#"
source s from "*.s" {
  warn GROW forbid tok:";" message "m" fix "{tok};"
}
"#,
    );

    let options = FixOptions {
        max_passes: 3,
        respect_suppressions: true,
    };

    // Act.
    let outcome = apply_fixes_to_source(&plan, "a.s", ";", &interner, options).unwrap();

    // Assert.
    assert_eq!(outcome.content, ";;;;;;;;");
    assert_eq!(outcome.passes, 3);
    assert!(matches!(outcome.status, FixStatus::MaxPassesReached { remaining } if remaining > 0));
}

#[test]
fn apply_fixes_to_source_with_predicate_skips_disallowed_rule() {
    // Arrange.
    let (plan, interner) = compile(
        r#"
source s from "*.s" {
  warn FIRST forbid "a" message "m" fix "A"
  warn SECOND forbid "b" message "m" fix "B"
}
"#,
    );

    // Act.
    let outcome = apply_fixes_to_source_with(&plan, "a.s", "a b", &interner, FixOptions::default(), |diag| {
        interner.resolve(diag.rule_id) == "SECOND"
    })
    .unwrap();

    // Assert.
    assert_eq!(outcome.content, "a B");
    assert_eq!(outcome.applied_count, 1);
}

#[test]
fn apply_fixes_to_source_newline_blank_line_preserves_indentation() {
    // Arrange.
    let (plan, interner) = compile(
        r#"
source s from "*.s" {
  info BLANK_LINE
    forbid "}" nl:newline not followed by newline kw:"rule"
    report kw
    message "Add a blank line before 'rule'."
    fix after nl "\n"
}
"#,
    );

    let source = "  rule A {}\n  rule B {}\n";

    // Act.
    let outcome = apply_fixes_to_source(&plan, "a.s", source, &interner, FixOptions::default()).unwrap();

    // Assert.
    assert_eq!(outcome.content, "  rule A {}\n\n  rule B {}\n");
    assert_eq!(outcome.status, FixStatus::Converged);
}

#[test]
fn apply_fixes_to_source_doc_comment_blank_line_ignores_prose_commas() {
    // Arrange.
    let (plan, interner) = compile(
        r#"
source Rust from "**/*.rs" {
  ignore comments "//", "/*".."*/" except "///"
  ignore strings "\""

  warn BLANK_LINE_BEFORE_DOC_MEMBER
    forbid "," nl:newline not followed by newline doc:doc_comment
    report doc
    message "Add a blank line before documented member."
    fix after nl "\n"
}
"#,
    );
    let source = concat!(
        "/// First line,\n",
        "/// second line.\n",
        "pub enum Color {\n",
        "    /// Standard black,\n",
        "    Black,\n",
        "    /// Standard red.\n",
        "    Red,\n",
        "    // regular note,\n",
        "    /// Standard blue.\n",
        "    Blue,\n",
        "}\n",
    );

    // Act.
    let outcome = apply_fixes_to_source(&plan, "color.rs", source, &interner, FixOptions::default()).unwrap();

    // Assert.
    assert_eq!(
        outcome.content,
        concat!(
            "/// First line,\n",
            "/// second line.\n",
            "pub enum Color {\n",
            "    /// Standard black,\n",
            "    Black,\n",
            "\n",
            "    /// Standard red.\n",
            "    Red,\n",
            "    // regular note,\n",
            "    /// Standard blue.\n",
            "    Blue,\n",
            "}\n",
        )
    );

    assert_eq!(outcome.applied_count, 1);
    assert_eq!(outcome.status, FixStatus::Converged);
}

#[test]
fn evaluate_source_skip_captures_delim_anchor_for_contains_filter() {
    // Arrange.
    let (plan, _) = compile(
        r#"
source rs from "**/*.rs" {
  ignore comments "//"
  ignore strings "\""
  warn CONTROL_BLOCK
    forbid "if" ... body:braces
    where body contains ("return" | "continue" | "break")
    message "Control-transfer block."
}
"#,
    );
    let mut table = SourceTable::new();
    let id = table.add(
        "a.rs",
        "fn f(a: bool, b: bool) {\n  if a { work(); }\n  if b { return; }\n}\n",
    );

    // Act.
    let diags = evaluate_source(&plan, table.get(id)).unwrap();

    // Assert.
    assert_eq!(diags.len(), 1);
    assert_eq!(table.get(id).position(diags[0].location.unwrap().span.start).line, 3);
}
