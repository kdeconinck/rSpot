// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Hand-written scanner for `.rspot` definition files.
use super::{DefLexError, DefToken, DefTokenKind};
use crate::Span;

/// Lexes a `.rspot` definition file into a sequence of [`DefToken`] values.
pub fn lex_definition(source: &str) -> Result<Vec<DefToken>, DefLexError> {
    Scanner::new(source).scan_all()
}

struct Scanner<'a> {
    source: &'a str,
    cursor: usize,
}

impl<'a> Scanner<'a> {
    fn new(source: &'a str) -> Self {
        Self { source, cursor: 0 }
    }

    fn scan_all(&mut self) -> Result<Vec<DefToken>, DefLexError> {
        let mut tokens = Vec::new();

        while let Some(token) = self.next_token()? {
            tokens.push(token);
        }

        Ok(tokens)
    }

    fn next_token(&mut self) -> Result<Option<DefToken>, DefLexError> {
        self.skip_trivia();

        let start = self.cursor;
        let Some(ch) = self.bump() else {
            return Ok(None);
        };

        let token = match ch {
            '{' => DefToken::new(DefTokenKind::OpenBrace, span(start, self.cursor)),
            '}' => DefToken::new(DefTokenKind::CloseBrace, span(start, self.cursor)),
            '"' => self.read_string(start)?,
            ch if is_ident_start(ch) => self.read_ident(start),
            other => {
                return Err(DefLexError::UnexpectedChar {
                    ch: other,
                    span: span(start, self.cursor),
                });
            }
        };

        Ok(Some(token))
    }

    fn skip_trivia(&mut self) {
        loop {
            if self.peek().is_some_and(char::is_whitespace) {
                let _ = self.bump();

                continue;
            }

            if self.source[self.cursor..].starts_with("//") {
                self.skip_line_comment();

                continue;
            }

            break;
        }
    }

    fn skip_line_comment(&mut self) {
        while let Some(ch) = self.bump() {
            if ch == '\n' {
                break;
            }
        }
    }

    fn read_ident(&mut self, start: usize) -> DefToken {
        while self.peek().is_some_and(is_ident_part) {
            let _ = self.bump();
        }

        DefToken::new(DefTokenKind::Ident, span(start, self.cursor))
    }

    fn read_string(&mut self, start: usize) -> Result<DefToken, DefLexError> {
        while let Some(ch) = self.bump() {
            if ch == '\\' {
                let _ = self.bump();
                continue;
            }

            if ch == '"' {
                return Ok(DefToken::new(DefTokenKind::String, span(start, self.cursor)));
            }
        }

        Err(DefLexError::UnterminatedString {
            span: span(start, self.cursor),
        })
    }

    fn peek(&self) -> Option<char> {
        self.source[self.cursor..].chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.cursor += ch.len_utf8();

        Some(ch)
    }
}

fn is_ident_start(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ch == '_'
}

fn is_ident_part(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

fn span(start: usize, end: usize) -> Span {
    let start_u32 = u32::try_from(start).expect("definition file exceeds 4 GiB");
    let end_u32 = u32::try_from(end).expect("definition file exceeds 4 GiB");

    Span::new(start_u32, end_u32)
}

#[cfg(test)]
mod tests {
    use super::lex_definition;
    use crate::{DefLexError, DefToken, DefTokenKind, Span};

    #[test]
    fn lex_definition_empty_input_returns_no_tokens() {
        // Arrange.
        let source = "";

        // Act.
        let tokens = lex_definition(source).unwrap();

        // Assert.
        assert!(tokens.is_empty());
    }

    #[test]
    fn lex_definition_whitespace_and_comment_are_skipped() {
        // Arrange.
        let source = "  // ignore me\n\t";

        // Act.
        let tokens = lex_definition(source).unwrap();

        // Assert.
        assert!(tokens.is_empty());
    }

    #[test]
    fn lex_definition_identifier_emits_ident_with_exact_span() {
        // Arrange.
        let source = "  NO_TODO";

        // Act.
        let tokens = lex_definition(source).unwrap();

        // Assert.
        assert_eq!(tokens, vec![DefToken::new(DefTokenKind::Ident, Span::new(2, 9))]);
    }

    #[test]
    fn lex_definition_string_literal_emits_string_with_exact_span() {
        // Arrange.
        let source = r#""TODO""#;

        // Act.
        let tokens = lex_definition(source).unwrap();

        // Assert.
        assert_eq!(tokens, vec![DefToken::new(DefTokenKind::String, Span::new(0, 6))]);
    }

    #[test]
    fn lex_definition_string_with_escaped_quote_keeps_literal_intact() {
        // Arrange.
        let source = r#""say \"hi\"""#;

        // Act.
        let tokens = lex_definition(source).unwrap();

        // Assert.
        assert_eq!(tokens, vec![DefToken::new(DefTokenKind::String, Span::new(0, 12))]);
    }

    #[test]
    fn lex_definition_braces_emit_open_and_close_tokens() {
        // Arrange.
        let source = "{ }";

        // Act.
        let tokens = lex_definition(source).unwrap();

        // Assert.
        assert_eq!(
            tokens,
            vec![
                DefToken::new(DefTokenKind::OpenBrace, Span::new(0, 1)),
                DefToken::new(DefTokenKind::CloseBrace, Span::new(2, 3)),
            ]
        );
    }

    #[test]
    fn lex_definition_unexpected_char_returns_error_with_span() {
        // Arrange.
        let source = "ok @";

        // Act.
        let err = lex_definition(source).unwrap_err();

        // Assert.
        assert_eq!(
            err,
            DefLexError::UnexpectedChar {
                ch: '@',
                span: Span::new(3, 4),
            }
        );
    }

    #[test]
    fn lex_definition_unterminated_string_returns_error_with_span() {
        // Arrange.
        let source = "\"TODO";

        // Act.
        let err = lex_definition(source).unwrap_err();

        // Assert.
        assert_eq!(err, DefLexError::UnterminatedString { span: Span::new(0, 5) });
    }
}
