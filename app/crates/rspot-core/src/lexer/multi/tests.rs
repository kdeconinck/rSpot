// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Unit tests for multi-token lexing, skips, and patterns.
use super::lex_literals;
use crate::{Span, Token, TokenDef, TokenId};

fn def(id: u32, literal: &str) -> TokenDef {
    TokenDef::literal(TokenId(id), literal)
}

#[test]
fn lex_literals_empty_source_produces_empty_stream() {
    // Arrange.
    let tokens = [def(0, "==")];

    // Act.
    let stream = lex_literals("", &tokens);

    // Assert.
    assert!(stream.is_empty());
}

#[test]
fn lex_literals_empty_token_list_records_whole_source_as_unknown() {
    // Arrange.
    let source = "hello";

    // Act.
    let stream = lex_literals(source, &[]);

    // Assert.
    assert_eq!(stream.unknown_spans(), &[Span::new(0, 5)]);
}

#[test]
fn lex_literals_overlapping_equals_prefers_double_equals() {
    // Arrange.
    let tokens = [def(0, "="), def(1, "==")];

    // Act.
    let stream = lex_literals("==", &tokens);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(1), Span::new(0, 2))]);
}

#[test]
fn lex_literals_overlapping_equals_still_matches_single_equals() {
    // Arrange.
    let tokens = [def(0, "="), def(1, "==")];

    // Act.
    let stream = lex_literals("a=b", &tokens);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(1, 2))]);
}

#[test]
fn lex_literals_overlapping_colon_prefers_define_operator() {
    // Arrange.
    let tokens = [def(0, ":"), def(1, ":=")];

    // Act.
    let stream = lex_literals(":=:", &tokens);

    // Assert.
    assert_eq!(
        stream.tokens(),
        &[
            Token::new(TokenId(1), Span::new(0, 2)),
            Token::new(TokenId(0), Span::new(2, 3)),
        ]
    );
}

#[test]
fn lex_literals_multiple_literals_emits_tokens_in_source_order() {
    // Arrange.
    let tokens = [def(0, "TODO"), def(1, "FIXME")];

    // Act.
    let stream = lex_literals("FIXME then TODO", &tokens);

    // Assert.
    assert_eq!(
        stream.tokens(),
        &[
            Token::new(TokenId(1), Span::new(0, 5)),
            Token::new(TokenId(0), Span::new(11, 15)),
        ]
    );
}

#[test]
fn lex_literals_multibyte_utf8_advances_safely_over_unknown_text() {
    // Arrange.
    let tokens = [def(0, "TODO")];

    // Act.
    let stream = lex_literals("café TODO", &tokens);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(6, 10))]);
}

#[test]
fn lex_literals_keyword_does_not_match_prefix_of_identifier() {
    // Arrange.
    let tokens = [def(0, "if")];

    // Act.
    let stream = lex_literals("iff", &tokens);

    // Assert.
    assert!(stream.is_empty());
}

#[test]
fn lex_literals_keyword_does_not_match_suffix_of_identifier() {
    // Arrange.
    let tokens = [def(0, "if")];

    // Act.
    let stream = lex_literals("elif", &tokens);

    // Assert.
    assert!(stream.is_empty());
}

#[test]
fn lex_literals_keyword_matches_between_punctuation() {
    // Arrange.
    let tokens = [def(0, "if")];

    // Act.
    let stream = lex_literals("foo.if(x)", &tokens);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(4, 6))]);
}

#[test]
fn lex_literals_keyword_type_does_not_split_typedef() {
    // Arrange.
    let tokens = [def(0, "type")];

    // Act.
    let stream = lex_literals("typedef type", &tokens);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(8, 12))]);
}

#[test]
fn lex_literals_symbol_matches_adjacent_to_identifiers() {
    // Arrange.
    let tokens = [def(0, ":=")];

    // Act.
    let stream = lex_literals("x:=y", &tokens);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(1, 3))]);
}

#[test]
fn lex_literals_with_comments_skips_line_comment_until_newline() {
    // Arrange.
    let tokens = [def(0, "TODO")];
    let comments = [crate::CommentSpec::Line {
        prefix: "//".to_string(),
    }];

    // Act.
    let stream = super::lex_literals_with_comments("// TODO\nTODO", &tokens, &comments);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(8, 12))]);
}

#[test]
fn lex_literals_with_comments_skips_line_comment_at_eof_without_newline() {
    // Arrange.
    let tokens = [def(0, "TODO")];
    let comments = [crate::CommentSpec::Line {
        prefix: "#".to_string(),
    }];

    // Act.
    let stream = super::lex_literals_with_comments("# TODO", &tokens, &comments);

    // Assert.
    assert!(stream.is_empty());
}

#[test]
fn lex_literals_with_comments_skips_block_comment_range() {
    // Arrange.
    let tokens = [def(0, "TODO")];
    let comments = [crate::CommentSpec::Block {
        start: "/*".to_string(),
        end: "*/".to_string(),
    }];

    // Act.
    let stream = super::lex_literals_with_comments("/* TODO\nTODO */ TODO", &tokens, &comments);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(16, 20))]);
}

#[test]
fn lex_literals_with_comments_unterminated_block_comment_skips_to_eof() {
    // Arrange.
    let tokens = [def(0, "TODO")];
    let comments = [crate::CommentSpec::Block {
        start: "/*".to_string(),
        end: "*/".to_string(),
    }];

    // Act.
    let stream = super::lex_literals_with_comments("/* TODO", &tokens, &comments);

    // Assert.
    assert!(stream.is_empty());
}

#[test]
fn lex_literals_with_comments_line_marker_inside_block_comment_is_ignored() {
    // Arrange.
    let tokens = [def(0, "TODO")];
    let comments = [
        crate::CommentSpec::Line {
            prefix: "//".to_string(),
        },
        crate::CommentSpec::Block {
            start: "/*".to_string(),
            end: "*/".to_string(),
        },
    ];

    // Act.
    let stream = super::lex_literals_with_comments("/* // TODO */ TODO", &tokens, &comments);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(14, 18))]);
}

#[test]
fn lex_literals_with_comments_block_marker_inside_line_comment_does_not_open_block() {
    // Arrange.
    let tokens = [def(0, "TODO")];
    let comments = [
        crate::CommentSpec::Line {
            prefix: "//".to_string(),
        },
        crate::CommentSpec::Block {
            start: "/*".to_string(),
            end: "*/".to_string(),
        },
    ];

    // Act.
    let stream = super::lex_literals_with_comments("// /*\nTODO", &tokens, &comments);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(6, 10))]);
}

#[test]
fn lex_literals_with_comments_prefers_comment_over_shorter_token() {
    // Arrange.
    let tokens = [def(0, "/")];
    let comments = [crate::CommentSpec::Line {
        prefix: "//".to_string(),
    }];

    // Act.
    let stream = super::lex_literals_with_comments("// not slashes", &tokens, &comments);

    // Assert.
    assert!(stream.is_empty());
}

#[test]
fn lex_literals_ignoring_skips_escaped_quote_inside_double_quoted_string() {
    // Arrange.
    let tokens = [def(0, "TODO")];
    let strings = [crate::StringSpec {
        start: "\"".to_string(),
        end: "\"".to_string(),
        escape: crate::StringEscape::Backslash,
    }];
    let ignore = crate::IgnoreRules {
        comments: &[],
        comment_exceptions: &[],
        strings: &strings,
        interpolations: &[],
    };

    // Act.
    let stream = super::lex_literals_ignoring(r#""say \"TODO\"" TODO"#, &tokens, ignore);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(15, 19))]);
}

#[test]
fn lex_literals_ignoring_escaped_backslash_does_not_escape_closing_quote() {
    // Arrange.
    let tokens = [def(0, "TODO")];
    let strings = [crate::StringSpec {
        start: "\"".to_string(),
        end: "\"".to_string(),
        escape: crate::StringEscape::Backslash,
    }];
    let ignore = crate::IgnoreRules {
        comments: &[],
        comment_exceptions: &[],
        strings: &strings,
        interpolations: &[],
    };

    // Act.
    let stream = super::lex_literals_ignoring(r#""path\\" TODO"#, &tokens, ignore);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(9, 13))]);
}

#[test]
fn lex_literals_ignoring_skips_multiline_verbatim_string_with_doubled_quotes() {
    // Arrange.
    let tokens = [def(0, "TODO")];
    let strings = [crate::StringSpec {
        start: "@\"".to_string(),
        end: "\"".to_string(),
        escape: crate::StringEscape::DoubledEnd,
    }];
    let ignore = crate::IgnoreRules {
        comments: &[],
        comment_exceptions: &[],
        strings: &strings,
        interpolations: &[],
    };

    // Act.
    let stream = super::lex_literals_ignoring("@\"line1\n\"\"TODO\"\"\nline2\" TODO", &tokens, ignore);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(24, 28))]);
}

#[test]
fn lex_literals_ignoring_verbatim_string_treats_backslash_as_literal() {
    // Arrange.
    let tokens = [def(0, "TODO")];
    let strings = [crate::StringSpec {
        start: "@\"".to_string(),
        end: "\"".to_string(),
        escape: crate::StringEscape::DoubledEnd,
    }];
    let ignore = crate::IgnoreRules {
        comments: &[],
        comment_exceptions: &[],
        strings: &strings,
        interpolations: &[],
    };

    // Act.
    let stream = super::lex_literals_ignoring(r#"@"C:\dir\" TODO"#, &tokens, ignore);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(11, 15))]);
}

#[test]
fn lex_literals_ignoring_skips_backtick_string_with_literal_backslash() {
    // Arrange.
    let tokens = [def(0, "TODO")];
    let strings = [crate::StringSpec {
        start: "`".to_string(),
        end: "`".to_string(),
        escape: crate::StringEscape::None,
    }];
    let ignore = crate::IgnoreRules {
        comments: &[],
        comment_exceptions: &[],
        strings: &strings,
        interpolations: &[],
    };

    // Act.
    let stream = super::lex_literals_ignoring("`TODO \\` TODO", &tokens, ignore);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(9, 13))]);
}

#[test]
fn lex_literals_ignoring_comment_marker_inside_string_is_ignored() {
    // Arrange.
    let tokens = [def(0, "TODO")];
    let comments = [crate::CommentSpec::Line {
        prefix: "//".to_string(),
    }];
    let strings = [crate::StringSpec {
        start: "\"".to_string(),
        end: "\"".to_string(),
        escape: crate::StringEscape::Backslash,
    }];
    let ignore = crate::IgnoreRules {
        comments: &comments,
        comment_exceptions: &[],
        strings: &strings,
        interpolations: &[],
    };

    // Act.
    let stream = super::lex_literals_ignoring("\"http://example\" TODO", &tokens, ignore);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(17, 21))]);
}

#[test]
fn lex_literals_ignoring_string_marker_inside_comment_is_ignored() {
    // Arrange.
    let tokens = [def(0, "TODO")];
    let comments = [crate::CommentSpec::Line {
        prefix: "//".to_string(),
    }];
    let strings = [crate::StringSpec {
        start: "'".to_string(),
        end: "'".to_string(),
        escape: crate::StringEscape::Backslash,
    }];
    let ignore = crate::IgnoreRules {
        comments: &comments,
        comment_exceptions: &[],
        strings: &strings,
        interpolations: &[],
    };

    // Act.
    let stream = super::lex_literals_ignoring("// don't skip\nTODO", &tokens, ignore);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(14, 18))]);
}

#[test]
fn lex_literals_ignoring_interpolated_string_exposes_expression_hole() {
    // Arrange.
    let tokens = [def(0, "TODO")];
    let strings = [crate::StringSpec {
        start: "\"".to_string(),
        end: "\"".to_string(),
        escape: crate::StringEscape::Backslash,
    }];
    let interpolations = [crate::InterpSpec {
        prefix: "$\"".to_string(),
        end: "\"".to_string(),
        expr_open: "{".to_string(),
        nest_open: '{',
        expr_close: '}',
        escape: crate::StringEscape::Backslash,
    }];
    let ignore = crate::IgnoreRules {
        comments: &[],
        comment_exceptions: &[],
        strings: &strings,
        interpolations: &interpolations,
    };

    // Act.
    let stream = super::lex_literals_ignoring("$\"TODO {TODO} TODO\"", &tokens, ignore);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(8, 12))]);
}

#[test]
fn lex_literals_ignoring_escaped_braces_in_interpolated_string_are_skipped() {
    // Arrange.
    let tokens = [def(0, "TODO")];
    let interpolations = [crate::InterpSpec {
        prefix: "$\"".to_string(),
        end: "\"".to_string(),
        expr_open: "{".to_string(),
        nest_open: '{',
        expr_close: '}',
        escape: crate::StringEscape::Backslash,
    }];
    let ignore = crate::IgnoreRules {
        interpolations: &interpolations,
        ..crate::IgnoreRules::default()
    };

    // Act.
    let stream = super::lex_literals_ignoring("$\"{{TODO}}\"", &tokens, ignore);

    // Assert.
    assert!(stream.is_empty());
}

#[test]
fn lex_literals_ignoring_template_literal_overrides_plain_backtick_rule() {
    // Arrange.
    let tokens = [def(0, "TODO")];
    let strings = [crate::StringSpec {
        start: "`".to_string(),
        end: "`".to_string(),
        escape: crate::StringEscape::None,
    }];
    let interpolations = [crate::InterpSpec {
        prefix: "`".to_string(),
        end: "`".to_string(),
        expr_open: "${".to_string(),
        nest_open: '{',
        expr_close: '}',
        escape: crate::StringEscape::Backslash,
    }];
    let ignore = crate::IgnoreRules {
        comments: &[],
        comment_exceptions: &[],
        strings: &strings,
        interpolations: &interpolations,
    };

    // Act.
    let stream = super::lex_literals_ignoring("`TODO ${TODO} TODO`", &tokens, ignore);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(8, 12))]);
}

#[test]
fn lex_literals_ignoring_nested_braces_inside_hole_keep_tail_ignored() {
    // Arrange.
    let tokens = [def(0, "TODO")];
    let interpolations = [crate::InterpSpec {
        prefix: "$\"".to_string(),
        end: "\"".to_string(),
        expr_open: "{".to_string(),
        nest_open: '{',
        expr_close: '}',
        escape: crate::StringEscape::Backslash,
    }];
    let ignore = crate::IgnoreRules {
        interpolations: &interpolations,
        ..crate::IgnoreRules::default()
    };

    // Act.
    let stream = super::lex_literals_ignoring("$\"{new { x = 1 }} TODO\"", &tokens, ignore);

    // Assert.
    assert!(stream.is_empty());
}

#[test]
fn lex_literals_ignoring_nested_interpolated_string_tracks_both_levels() {
    // Arrange.
    let tokens = [def(0, "TODO")];
    let interpolations = [crate::InterpSpec {
        prefix: "$\"".to_string(),
        end: "\"".to_string(),
        expr_open: "{".to_string(),
        nest_open: '{',
        expr_close: '}',
        escape: crate::StringEscape::Backslash,
    }];
    let ignore = crate::IgnoreRules {
        interpolations: &interpolations,
        ..crate::IgnoreRules::default()
    };

    // Act.
    let stream = super::lex_literals_ignoring("$\"a {$\"TODO {TODO} TODO\"} TODO\"", &tokens, ignore);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(13, 17))]);
}

#[test]
fn lex_literals_builtin_ident_matches_identifier_span() {
    // Arrange.
    let tokens = [TokenDef {
        id: TokenId(0),
        pattern: crate::TokenPattern::Ident,
    }];

    // Act.
    let stream = lex_literals("  _foo123 ", &tokens);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(2, 9))]);
}

#[test]
fn lex_literals_builtin_ident_loses_tie_to_keyword_literal() {
    // Arrange.
    let tokens = [
        TokenDef {
            id: TokenId(0),
            pattern: crate::TokenPattern::Ident,
        },
        def(1, "if"),
    ];

    // Act.
    let stream = lex_literals("if", &tokens);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(1), Span::new(0, 2))]);
}

#[test]
fn lex_literals_builtin_ident_beats_shorter_keyword_prefix() {
    // Arrange.
    let tokens = [
        TokenDef {
            id: TokenId(0),
            pattern: crate::TokenPattern::Ident,
        },
        def(1, "if"),
    ];

    // Act.
    let stream = lex_literals("iff", &tokens);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(0, 3))]);
}

#[test]
fn lex_literals_builtin_int_matches_digit_run() {
    // Arrange.
    let tokens = [TokenDef {
        id: TokenId(0),
        pattern: crate::TokenPattern::Int,
    }];

    // Act.
    let stream = lex_literals("x = 420;", &tokens);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(4, 7))]);
}

#[test]
fn lex_literals_builtin_str_matches_quoted_string_with_escapes() {
    // Arrange.
    let tokens = [TokenDef {
        id: TokenId(0),
        pattern: crate::TokenPattern::Str,
    }];

    // Act.
    let stream = lex_literals(r#"msg = "hi \"there\"""#, &tokens);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(6, 20))]);
}

#[test]
fn lex_literals_builtin_newline_matches_crlf_and_lf() {
    // Arrange.
    let tokens = [TokenDef {
        id: TokenId(0),
        pattern: crate::TokenPattern::Newline,
    }];

    // Act.
    let stream = lex_literals("a\r\nb\nc", &tokens);

    // Assert.
    assert_eq!(
        stream.tokens(),
        &[
            Token::new(TokenId(0), Span::new(1, 3)),
            Token::new(TokenId(0), Span::new(4, 5)),
        ]
    );
}

#[test]
fn lex_literals_custom_char_range_matches_hex_literal() {
    // Arrange.
    let expr = crate::TokenExpr::OneOrMore(Box::new(crate::TokenExpr::Alt(vec![
        crate::TokenExpr::Range { start: '0', end: '9' },
        crate::TokenExpr::Range { start: 'a', end: 'f' },
    ])));
    let tokens = [TokenDef {
        id: TokenId(0),
        pattern: crate::TokenPattern::Custom(expr),
    }];

    // Act.
    let stream = lex_literals("  1a9f! ", &tokens);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(2, 6))]);
}

#[test]
fn lex_literals_custom_negated_char_class_stops_at_excluded_char() {
    // Arrange.
    let expr = crate::TokenExpr::Seq(vec![
        crate::TokenExpr::Char('#'),
        crate::TokenExpr::ZeroOrMore(Box::new(crate::TokenExpr::Negated(Box::new(crate::TokenExpr::Char(
            '\n',
        ))))),
    ]);
    let tokens = [TokenDef {
        id: TokenId(0),
        pattern: crate::TokenPattern::Custom(expr),
    }];

    // Act.
    let stream = lex_literals("# note\nnext", &tokens);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(0, 6))]);
}

#[test]
fn lex_literals_custom_optional_prefix_matches_with_and_without_sign() {
    // Arrange.
    let expr = crate::TokenExpr::Seq(vec![
        crate::TokenExpr::Optional(Box::new(crate::TokenExpr::Char('-'))),
        crate::TokenExpr::OneOrMore(Box::new(crate::TokenExpr::Range { start: '0', end: '9' })),
    ]);
    let tokens = [TokenDef {
        id: TokenId(0),
        pattern: crate::TokenPattern::Custom(expr),
    }];

    // Act.
    let stream = lex_literals("-7 42", &tokens);

    // Assert.
    assert_eq!(
        stream.tokens(),
        &[
            Token::new(TokenId(0), Span::new(0, 2)),
            Token::new(TokenId(0), Span::new(3, 5)),
        ]
    );
}

#[test]
fn lex_literals_paired_parens_matches_nested_group() {
    // Arrange.
    let tokens = [TokenDef {
        id: TokenId(0),
        pattern: crate::TokenPattern::Parens,
    }];

    // Act.
    let stream = lex_literals("foo(a, (b + c))", &tokens);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(3, 15))]);
}

#[test]
fn lex_literals_paired_braces_matches_empty_group() {
    // Arrange.
    let tokens = [TokenDef {
        id: TokenId(0),
        pattern: crate::TokenPattern::Braces,
    }];

    // Act.
    let stream = lex_literals("if x {}", &tokens);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(5, 7))]);
}

#[test]
fn lex_literals_paired_brackets_returns_empty_when_unclosed() {
    // Arrange.
    let tokens = [TokenDef {
        id: TokenId(0),
        pattern: crate::TokenPattern::Brackets,
    }];

    // Act.
    let stream = lex_literals("arr[0", &tokens);

    // Assert.
    assert!(stream.is_empty());
}

#[test]
fn lex_literals_ignoring_paired_parens_ignores_delimiters_in_comments_and_strings() {
    // Arrange.
    let tokens = [TokenDef {
        id: TokenId(0),
        pattern: crate::TokenPattern::Parens,
    }];
    let comments = [crate::CommentSpec::Line {
        prefix: "//".to_string(),
    }];
    let strings = [crate::StringSpec {
        start: "\"".to_string(),
        end: "\"".to_string(),
        escape: crate::StringEscape::Backslash,
    }];
    let ignore = crate::IgnoreRules {
        comments: &comments,
        comment_exceptions: &[],
        strings: &strings,
        interpolations: &[],
    };

    // Act.
    let stream = super::lex_literals_ignoring("f(\")\", // )\n x)", &tokens, ignore);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(1, 15))]);
}

#[test]
fn lex_literals_ignoring_paired_parens_tracks_interpolated_strings() {
    // Arrange.
    let tokens = [TokenDef {
        id: TokenId(0),
        pattern: crate::TokenPattern::Parens,
    }];
    let interpolations = [crate::InterpSpec {
        prefix: "$\"".to_string(),
        end: "\"".to_string(),
        expr_open: "{".to_string(),
        nest_open: '{',
        expr_close: '}',
        escape: crate::StringEscape::Backslash,
    }];
    let ignore = crate::IgnoreRules {
        interpolations: &interpolations,
        ..crate::IgnoreRules::default()
    };

    // Act.
    let stream = super::lex_literals_ignoring("f($\") {g(1)}\")", &tokens, ignore);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(0), Span::new(1, 14))]);
}

#[test]
fn lex_literals_ignoring_str_token_still_matches_when_strings_ignored() {
    // Arrange.
    let tokens = [
        def(0, "TODO"),
        TokenDef {
            id: TokenId(1),
            pattern: crate::TokenPattern::Str,
        },
    ];

    let strings = [crate::StringSpec {
        start: "\"".to_string(),
        end: "\"".to_string(),
        escape: crate::StringEscape::Backslash,
    }];
    let ignore = crate::IgnoreRules {
        strings: &strings,
        ..crate::IgnoreRules::default()
    };

    // Act.
    let stream = super::lex_literals_ignoring("\"TODO\"", &tokens, ignore);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(1), Span::new(0, 6))]);
}

#[test]
fn lex_literals_ignoring_doc_comment_emits_declared_line_and_block_exceptions() {
    // Arrange.
    let tokens = [
        def(0, ","),
        TokenDef {
            id: TokenId(1),
            pattern: crate::TokenPattern::DocComment,
        },
    ];

    let comments = [
        crate::CommentSpec::Line {
            prefix: "//".to_string(),
        },
        crate::CommentSpec::Block {
            start: "/*".to_string(),
            end: "*/".to_string(),
        },
    ];

    let exceptions = [
        crate::CommentSpec::Line {
            prefix: "///".to_string(),
        },
        crate::CommentSpec::Block {
            start: "/**".to_string(),
            end: "*/".to_string(),
        },
    ];

    let ignore = crate::IgnoreRules {
        comments: &comments,
        comment_exceptions: &exceptions,
        ..crate::IgnoreRules::default()
    };

    // Act.
    let stream = super::lex_literals_ignoring("/// first,\n// second,\n/** block, */\n", &tokens, ignore);

    // Assert.
    assert_eq!(
        stream.tokens(),
        &[
            Token::new(TokenId(1), Span::new(0, 10)),
            Token::new(TokenId(1), Span::new(22, 35)),
        ]
    );
}

#[test]
fn lex_literals_ignoring_doc_comment_supports_custom_dsl_marker() {
    // Arrange.
    let tokens = [
        def(0, ","),
        TokenDef {
            id: TokenId(1),
            pattern: crate::TokenPattern::DocComment,
        },
    ];

    let comments = [crate::CommentSpec::Line {
        prefix: "--".to_string(),
    }];
    let exceptions = [crate::CommentSpec::Line {
        prefix: "---".to_string(),
    }];
    let ignore = crate::IgnoreRules {
        comments: &comments,
        comment_exceptions: &exceptions,
        ..crate::IgnoreRules::default()
    };

    // Act.
    let stream = super::lex_literals_ignoring("--- sql doc,\n-- plain,\n", &tokens, ignore);

    // Assert.
    assert_eq!(stream.tokens(), &[Token::new(TokenId(1), Span::new(0, 12))]);
}

#[test]
fn lex_literals_ignoring_skips_doc_comment_when_not_referenced() {
    // Arrange.
    let tokens = [def(0, ",")];
    let comments = [crate::CommentSpec::Line {
        prefix: "//".to_string(),
    }];
    let exceptions = [crate::CommentSpec::Line {
        prefix: "///".to_string(),
    }];
    let ignore = crate::IgnoreRules {
        comments: &comments,
        comment_exceptions: &exceptions,
        ..crate::IgnoreRules::default()
    };

    // Act.
    let stream = super::lex_literals_ignoring("/// first,\n", &tokens, ignore);

    // Assert.
    assert!(stream.tokens().is_empty());
}
