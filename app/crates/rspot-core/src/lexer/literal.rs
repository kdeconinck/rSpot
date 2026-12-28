// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Single-literal target lexer producing recognized tokens and unknown spans.
use crate::{Span, Token, TokenId, TokenStream};

/// Scans `source` for non-overlapping occurrences of `literal`, emitting `token_id` tokens and unknown spans.
pub fn lex_literal(source: &str, token_id: TokenId, literal: &str) -> TokenStream {
    let mut stream = TokenStream::new();

    if source.is_empty() {
        return stream;
    }

    if literal.is_empty() {
        push_unknown_if_non_empty(&mut stream, 0, source.len());

        return stream;
    }

    let mut cursor = 0;

    while let Some(offset) = source[cursor..].find(literal) {
        let match_start = cursor + offset;
        let match_end = match_start + literal.len();

        push_unknown_if_non_empty(&mut stream, cursor, match_start);
        stream.push_token(Token::new(token_id, span_from_usize(match_start, match_end)));
        cursor = match_end;
    }

    push_unknown_if_non_empty(&mut stream, cursor, source.len());

    stream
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
    use super::lex_literal;
    use crate::{Span, Token, TokenId};

    #[test]
    fn lex_literal_empty_source_produces_no_tokens() {
        // Arrange.
        let source = "";

        // Act.
        let stream = lex_literal(source, TokenId(0), "TODO");

        // Assert.
        assert!(stream.is_empty());
    }

    #[test]
    fn lex_literal_empty_literal_records_whole_source_as_unknown() {
        // Arrange.
        let source = "hello";

        // Act.
        let stream = lex_literal(source, TokenId(0), "");

        // Assert.
        assert_eq!(stream.unknown_spans(), &[Span::new(0, 5)]);
    }

    #[test]
    fn lex_literal_no_match_records_whole_source_as_unknown() {
        // Arrange.
        let source = "hello";

        // Act.
        let stream = lex_literal(source, TokenId(0), "TODO");

        // Assert.
        assert_eq!(stream.unknown_spans(), &[Span::new(0, 5)]);
    }

    #[test]
    fn lex_literal_single_match_emits_token_span() {
        // Arrange.
        let source = "a TODO b";

        // Act.
        let stream = lex_literal(source, TokenId(3), "TODO");

        // Assert.
        assert_eq!(stream.tokens(), &[Token::new(TokenId(3), Span::new(2, 6))]);
    }

    #[test]
    fn lex_literal_single_match_records_surrounding_unknown_spans() {
        // Arrange.
        let source = "a TODO b";

        // Act.
        let stream = lex_literal(source, TokenId(3), "TODO");

        // Assert.
        assert_eq!(stream.unknown_spans(), &[Span::new(0, 2), Span::new(6, 8)]);
    }

    #[test]
    fn lex_literal_multiple_matches_emits_all_tokens_in_order() {
        // Arrange.
        let source = "TODO x TODO";

        // Act.
        let stream = lex_literal(source, TokenId(1), "TODO");

        // Assert.
        assert_eq!(
            stream.tokens(),
            &[
                Token::new(TokenId(1), Span::new(0, 4)),
                Token::new(TokenId(1), Span::new(7, 11)),
            ]
        );
    }

    #[test]
    fn lex_literal_adjacent_matches_emits_consecutive_tokens() {
        // Arrange.
        let source = "TODOTODO";

        // Act.
        let stream = lex_literal(source, TokenId(1), "TODO");

        // Assert.
        assert_eq!(
            stream.tokens(),
            &[
                Token::new(TokenId(1), Span::new(0, 4)),
                Token::new(TokenId(1), Span::new(4, 8)),
            ]
        );
    }

    #[test]
    fn lex_literal_adjacent_matches_records_no_unknown_spans() {
        // Arrange.
        let source = "TODOTODO";

        // Act.
        let stream = lex_literal(source, TokenId(1), "TODO");

        // Assert.
        assert!(stream.unknown_spans().is_empty());
    }
}
