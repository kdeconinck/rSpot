// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Ordered stream of recognized tokens and skipped unknown source spans.
use super::Token;
use crate::Span;

/// Stores recognized [`Token`] values alongside unrecognized byte spans.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TokenStream {
    tokens: Vec<Token>,
    unknown_spans: Vec<Span>,
}

impl TokenStream {
    /// Creates an empty token stream.
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends a recognized token to the stream.
    pub fn push_token(&mut self, token: Token) {
        self.tokens.push(token);
    }

    /// Records a skipped span that matched no registered token.
    pub fn push_unknown(&mut self, span: Span) {
        self.unknown_spans.push(span);
    }

    /// Returns all recognized tokens in source order.
    pub fn tokens(&self) -> &[Token] {
        &self.tokens
    }

    /// Returns all recorded unknown spans in source order.
    pub fn unknown_spans(&self) -> &[Span] {
        &self.unknown_spans
    }

    /// Returns the number of recognized tokens.
    pub fn len(&self) -> usize {
        self.tokens.len()
    }

    /// Returns `true` if no tokens have been recorded.
    pub fn is_empty(&self) -> bool {
        self.tokens.is_empty()
    }

    /// Iterates over all recognized tokens in source order.
    pub fn iter(&self) -> impl Iterator<Item = &Token> {
        self.tokens.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::{Token, TokenStream};
    use crate::{Span, TokenId};

    #[test]
    fn push_token_appends_token_in_order() {
        // Arrange.
        let mut stream = TokenStream::new();
        let first = Token::new(TokenId(0), Span::new(0, 4));
        let second = Token::new(TokenId(1), Span::new(5, 8));

        // Act.
        stream.push_token(first);
        stream.push_token(second);

        // Assert.
        assert_eq!(stream.tokens(), &[first, second]);
    }

    #[test]
    fn push_unknown_records_span_in_order() {
        // Arrange.
        let mut stream = TokenStream::new();
        let span = Span::new(0, 3);

        // Act.
        stream.push_unknown(span);

        // Assert.
        assert_eq!(stream.unknown_spans(), &[span]);
    }

    #[test]
    fn len_with_two_tokens_returns_two() {
        // Arrange.
        let mut stream = TokenStream::new();

        stream.push_token(Token::new(TokenId(0), Span::new(0, 1)));
        stream.push_token(Token::new(TokenId(0), Span::new(2, 3)));

        // Act.
        let count = stream.len();

        // Assert.
        assert_eq!(count, 2);
    }

    #[test]
    fn is_empty_new_stream_returns_true() {
        // Arrange.
        let stream = TokenStream::new();

        // Act.
        let empty = stream.is_empty();

        // Assert.
        assert!(empty);
    }

    #[test]
    fn is_empty_with_only_unknown_span_returns_true() {
        // Arrange.
        let mut stream = TokenStream::new();

        stream.push_unknown(Span::new(0, 2));

        // Act.
        let empty = stream.is_empty();

        // Assert.
        assert!(empty);
    }

    #[test]
    fn iter_multiple_tokens_yields_source_order() {
        // Arrange.
        let mut stream = TokenStream::new();
        let first = Token::new(TokenId(0), Span::new(0, 2));
        let second = Token::new(TokenId(1), Span::new(3, 5));

        stream.push_token(first);
        stream.push_token(second);

        // Act.
        let collected: Vec<Token> = stream.iter().copied().collect();

        // Assert.
        assert_eq!(collected, vec![first, second]);
    }
}
