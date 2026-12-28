// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Single-pass multi-literal target lexer with longest-match priority.

use crate::{CommentSpec, Span, Token, TokenDef, TokenStream};

/// Scans `source` once against `tokens`, preferring the longest matching literal at each position.
pub fn lex_literals(source: &str, tokens: &[TokenDef]) -> TokenStream {
    lex_literals_with_comments(source, tokens, &[])
}

/// Scans `source` once against `tokens`, skipping ranges matched by `comments` with no emitted tokens.
pub fn lex_literals_with_comments(source: &str, tokens: &[TokenDef], comments: &[CommentSpec]) -> TokenStream {
    let mut stream = TokenStream::new();
    let mut cursor = 0;
    let mut unknown_start = 0;

    while cursor < source.len() {
        if let Some(comment) = find_longest_comment(source, cursor, comments) {
            push_unknown_if_non_empty(&mut stream, unknown_start, cursor);
            cursor = skip_comment(source, cursor, comment);
            unknown_start = cursor;
            continue;
        }

        if let Some(matched) = find_longest_match(source, cursor, tokens) {
            let match_end = cursor + matched.literal.len();
            push_unknown_if_non_empty(&mut stream, unknown_start, cursor);
            stream.push_token(Token::new(matched.id, span_from_usize(cursor, match_end)));
            cursor = match_end;
            unknown_start = cursor;
            continue;
        }

        let ch = source[cursor..].chars().next().expect("cursor < source.len()");
        cursor += ch.len_utf8();
    }

    push_unknown_if_non_empty(&mut stream, unknown_start, source.len());

    stream
}

fn find_longest_comment<'a>(source: &str, cursor: usize, comments: &'a [CommentSpec]) -> Option<&'a CommentSpec> {
    let mut best: Option<&CommentSpec> = None;

    for spec in comments {
        let marker = spec.start_marker();

        if marker.is_empty() || !source[cursor..].starts_with(marker) {
            continue;
        }

        if best.is_none_or(|current| marker.len() > current.start_marker().len()) {
            best = Some(spec);
        }
    }

    best
}

fn skip_comment(source: &str, cursor: usize, spec: &CommentSpec) -> usize {
    match spec {
        CommentSpec::Line { prefix } => {
            let mut pos = cursor + prefix.len();

            // Stop before the line break so line terminators remain intact for downstream rules.
            while pos < source.len() {
                let ch = source[pos..].chars().next().expect("pos < source.len()");

                if ch == '\n' || ch == '\r' {
                    break;
                }

                pos += ch.len_utf8();
            }

            pos
        }
        CommentSpec::Block { start, end } => {
            let body_start = cursor + start.len();

            match source[body_start..].find(end) {
                Some(rel) => body_start + rel + end.len(),
                None => source.len(),
            }
        }
    }
}

fn find_longest_match<'a>(source: &str, cursor: usize, tokens: &'a [TokenDef]) -> Option<&'a TokenDef> {
    let mut best: Option<&TokenDef> = None;

    for def in tokens {
        if !matches_literal(source, cursor, &def.literal) {
            continue;
        }

        if best.is_none_or(|current| def.literal.len() > current.literal.len()) {
            best = Some(def);
        }
    }

    best
}

// Alphanumeric literals must start and end on non-identifier boundaries so keywords never split identifiers.
fn matches_literal(source: &str, cursor: usize, literal: &str) -> bool {
    if literal.is_empty() || !source[cursor..].starts_with(literal) {
        return false;
    }

    let first_is_word = literal.chars().next().is_some_and(is_ident_char);
    let last_is_word = literal.chars().next_back().is_some_and(is_ident_char);

    if first_is_word && source[..cursor].chars().next_back().is_some_and(is_ident_char) {
        return false;
    }

    let end = cursor + literal.len();

    !(last_is_word && source[end..].chars().next().is_some_and(is_ident_char))
}

fn is_ident_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

fn push_unknown_if_non_empty(stream: &mut TokenStream, start: usize, end: usize) {
    if start < end {
        stream.push_unknown(span_from_usize(start, end));
    }
}

fn span_from_usize(start: usize, end: usize) -> Span {
    let start_u32 = u32::try_from(start).expect("source file exceeds 4 GiB");
    let end_u32 = u32::try_from(end).expect("source file exceeds 4 GiB");

    Span::new(start_u32, end_u32)
}

#[cfg(test)]
mod tests {
    use super::lex_literals;
    use crate::{Span, Token, TokenDef, TokenId};

    fn def(id: u32, literal: &str) -> TokenDef {
        TokenDef {
            id: TokenId(id),
            literal: literal.to_string(),
        }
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
}
