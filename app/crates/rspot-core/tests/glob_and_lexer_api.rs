// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! End-to-end characterization tests for `CompiledGlob`, glob helpers, and literal/comment lexing.
use rspot_core::{
    CommentSpec, CompiledGlob, IgnoreRules, InterpSpec, SkippedKind, StringEscape, StringSpec, TokenDef, TokenId,
    glob_excludes_subtree, glob_match, glob_may_match_dir, lex_literal, lex_literals, lex_literals_ignoring,
    lex_literals_with_comments, lex_literals_with_skipped, split_top_level, wildcard_match,
};

#[test]
fn compiled_glob_matches_segments_and_entry_with_double_star_and_wildcards() {
    // Arrange.
    let glob = CompiledGlob::new("src/**/test_*.rs");

    // Act.
    let results = [
        glob.matches_segments(&["src", "a", "b", "test_one.rs"]),
        glob.matches_entry(&["src"], "test_root.rs"),
        glob.matches_segments(&["src", "test_root.rs"]),
        glob.matches_segments(&["other", "test_one.rs"]),
        glob.matches_entry(&["src", "a"], "main.rs"),
    ];

    // Assert.
    assert_eq!(results, [true, true, true, false, false]);
}

#[test]
fn compiled_glob_may_match_dir_methods_distinguish_possible_and_pruned_dirs() {
    // Arrange.
    let exact = CompiledGlob::new("src/api/*.rs");
    let deep = CompiledGlob::new("src/**/gen/*.rs");

    // Act.
    let results = [
        exact.may_match_dir_segments(&["src"]),
        exact.may_match_dir_entry(&["src"], "api"),
        exact.may_match_dir_entry(&["src"], "web"),
        exact.may_match_dir_segments(&["src", "api", "nested"]),
        deep.may_match_dir_segments(&["src", "a", "b"]),
        deep.may_match_dir_entry(&["src", "a"], "gen"),
    ];

    // Assert.
    assert_eq!(results, [true, true, false, false, true, true]);
}

#[test]
fn compiled_glob_excludes_subtree_methods_handle_all_prefix_shapes() {
    // Arrange.
    let all = CompiledGlob::new("**");
    let vendor = CompiledGlob::new("**/vendor/**");
    let partial = CompiledGlob::new("src/*.rs");

    // Act.
    let results = [
        all.excludes_subtree_segments(&["any"]),
        vendor.excludes_subtree_segments(&["a", "vendor"]),
        vendor.excludes_subtree_entry(&["a"], "vendor"),
        vendor.excludes_subtree_entry(&["a"], "src"),
        partial.excludes_subtree_segments(&["src"]),
    ];

    // Assert.
    assert_eq!(results, [true, true, true, false, false]);
}

#[test]
fn glob_helpers_and_wildcard_match_handle_unicode_and_backtracking() {
    // Arrange.
    let pat = "a*é?z";

    // Act.
    let results = [
        wildcard_match(pat, "a123éXz"),
        wildcard_match(pat, "a123éXYZ"),
        glob_match("src/**/mod.rs", r"src\a\mod.rs"),
        glob_may_match_dir("src/**/mod.rs", "src/a/b"),
        glob_excludes_subtree("**/target/**", "app/target"),
    ];

    // Assert.
    assert_eq!(results, [true, false, true, true, true]);
}

#[test]
fn lex_literal_and_lex_literals_emit_matching_tokens() {
    // Arrange.
    let single = lex_literal("a TODO b", TokenId(0), "TODO");
    let defs = [TokenDef::literal(TokenId(1), "let")];

    // Act.
    let multi = lex_literals("let x = let", &defs);

    // Assert.
    assert_eq!((single.tokens().len(), multi.tokens().len()), (1, 2));
}

#[test]
fn lex_literals_with_comments_and_skipped_classifies_comments_and_strings() {
    // Arrange.
    let comments = [
        CommentSpec::Line {
            prefix: "//".to_string(),
        },
        CommentSpec::Block {
            start: "/*".to_string(),
            end: "*/".to_string(),
        },
    ];

    let strings = [StringSpec {
        start: "\"".to_string(),
        end: "\"".to_string(),
        escape: StringEscape::Backslash,
    }];
    let interp = [InterpSpec {
        prefix: "$\"".to_string(),
        end: "\"".to_string(),
        expr_open: "{".to_string(),
        nest_open: '{',
        expr_close: '}',
        escape: StringEscape::Backslash,
    }];
    let defs = [TokenDef::literal(TokenId(0), "BAD")];
    let source = "BAD // BAD\n/* BAD */ \"BAD\" $\"hi {BAD}\" BAD";

    // Act.
    let with_comments = lex_literals_with_comments(source, &defs, &comments);
    let ignore = IgnoreRules {
        comments: &comments,
        comment_exceptions: &[],
        strings: &strings,
        interpolations: &interp,
    };

    let (stream, skipped) = lex_literals_with_skipped(source, &defs, ignore);
    let ignoring = lex_literals_ignoring(source, &defs, ignore);

    // Assert.
    assert!(
        with_comments.tokens().len() == 4
            && stream.tokens().len() == 3
            && ignoring.tokens().len() == 3
            && skipped.iter().any(|s| s.kind == SkippedKind::Comment)
            && skipped.iter().any(|s| s.kind == SkippedKind::String)
    );
}

#[test]
fn split_top_level_respects_nested_delimiters_and_quotes() {
    // Arrange.
    let strings = [StringSpec {
        start: "\"".to_string(),
        end: "\"".to_string(),
        escape: StringEscape::Backslash,
    }];
    let ignore = IgnoreRules {
        comments: &[],
        comment_exceptions: &[],
        strings: &strings,
        interpolations: &[],
    };

    let input = r#"a(1, 2), "b,c", d[3, 4], e"#;

    // Act.
    let parts = split_top_level(input, ",", ignore);

    // Assert.
    assert_eq!(parts, vec!["a(1, 2)", r#""b,c""#, "d[3, 4]", "e"]);
}
