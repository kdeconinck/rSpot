// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Hand-written recursive-descent parser for `.rspot` definition files.
use super::{DefParseError, RuleAst, SourceAst};
use crate::{DefToken, DefTokenKind, Severity, Span, lex_definition};

/// Parses a `.rspot` definition containing a single `source` block and its rules.
pub fn parse_definition(source: &str) -> Result<SourceAst, DefParseError> {
    let tokens = lex_definition(source)?;
    let mut parser = Parser::new(source, &tokens);
    let ast = parser.parse_source()?;
    parser.expect_eof()?;

    Ok(ast)
}

struct ParsedString {
    value: String,
    span: Span,
}

struct Parser<'a> {
    source: &'a str,
    tokens: &'a [DefToken],
    cursor: usize,
}

impl<'a> Parser<'a> {
    fn new(source: &'a str, tokens: &'a [DefToken]) -> Self {
        Self {
            source,
            tokens,
            cursor: 0,
        }
    }

    fn parse_source(&mut self) -> Result<SourceAst, DefParseError> {
        self.expect_keyword("source")?;
        let name_token = self.expect_kind(DefTokenKind::Ident, "a source name")?;
        self.expect_keyword("from")?;
        let glob = self.expect_string("a file glob string")?;
        self.expect_kind(DefTokenKind::OpenBrace, "'{'")?;

        let mut rules = Vec::new();

        while let Some(token) = self.peek() {
            if token.kind == DefTokenKind::CloseBrace {
                break;
            }

            rules.push(self.parse_rule()?);
        }

        self.expect_kind(DefTokenKind::CloseBrace, "'}'")?;

        Ok(SourceAst {
            name: name_token.span.slice(self.source).to_string(),
            name_span: name_token.span,
            glob: glob.value,
            rules,
        })
    }

    fn parse_rule(&mut self) -> Result<RuleAst, DefParseError> {
        let severity = self.parse_severity()?;
        let id_token = self.expect_kind(DefTokenKind::Ident, "a rule identifier")?;
        self.expect_keyword("forbid")?;
        let literal = self.expect_string("a literal string to forbid")?;
        self.expect_keyword("message")?;
        let message = self.expect_string("a message string")?;

        Ok(RuleAst {
            severity,
            id: id_token.span.slice(self.source).to_string(),
            id_span: id_token.span,
            literal: literal.value,
            literal_span: literal.span,
            message: message.value,
        })
    }

    fn parse_severity(&mut self) -> Result<Severity, DefParseError> {
        let token = self.expect_kind(DefTokenKind::Ident, "'error', 'warn', or 'info'")?;

        match token.span.slice(self.source) {
            "error" => Ok(Severity::Error),
            "warn" => Ok(Severity::Warn),
            "info" => Ok(Severity::Info),
            other => Err(DefParseError::new(
                format!("expected 'error', 'warn', or 'info', found '{other}'"),
                token.span,
            )),
        }
    }

    fn expect_keyword(&mut self, expected: &str) -> Result<Span, DefParseError> {
        let token = self.expect_kind(DefTokenKind::Ident, &format!("'{expected}'"))?;
        let text = token.span.slice(self.source);

        if text == expected {
            Ok(token.span)
        } else {
            Err(DefParseError::new(
                format!("expected '{expected}', found '{text}'"),
                token.span,
            ))
        }
    }

    fn expect_string(&mut self, label: &str) -> Result<ParsedString, DefParseError> {
        let token = self.expect_kind(DefTokenKind::String, label)?;
        let raw = token.span.slice(self.source);

        Ok(ParsedString {
            value: unescape_string(raw),
            span: token.span,
        })
    }

    fn expect_kind(&mut self, kind: DefTokenKind, label: &str) -> Result<DefToken, DefParseError> {
        let Some(token) = self.peek().copied() else {
            return Err(DefParseError::new(
                format!("expected {label}, found end of input"),
                self.eof_span(),
            ));
        };

        if token.kind == kind {
            self.cursor += 1;

            Ok(token)
        } else {
            let found = token.span.slice(self.source);

            Err(DefParseError::new(
                format!("expected {label}, found '{found}'"),
                token.span,
            ))
        }
    }

    fn expect_eof(&self) -> Result<(), DefParseError> {
        if let Some(token) = self.peek() {
            let found = token.span.slice(self.source);

            return Err(DefParseError::new(
                format!("unexpected trailing token '{found}'"),
                token.span,
            ));
        }

        Ok(())
    }

    fn peek(&self) -> Option<&DefToken> {
        self.tokens.get(self.cursor)
    }

    fn eof_span(&self) -> Span {
        let eof = u32::try_from(self.source.len()).expect("definition file exceeds 4 GiB");

        Span::new(eof, eof)
    }
}

fn unescape_string(raw: &str) -> String {
    let inner = &raw[1..raw.len() - 1];
    let mut result = String::with_capacity(inner.len());
    let mut chars = inner.chars();

    while let Some(ch) = chars.next() {
        if ch != '\\' {
            result.push(ch);
            continue;
        }

        match chars.next() {
            Some('n') => result.push('\n'),
            Some('r') => result.push('\r'),
            Some('t') => result.push('\t'),
            Some('"') => result.push('"'),
            Some('\\') => result.push('\\'),
            Some(other) => {
                result.push('\\');
                result.push(other);
            }
            None => result.push('\\'),
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::parse_definition;
    use crate::{Severity, Span};

    const SAMPLE: &str = r#"
source txt from "**/*.txt" {
  warn NO_TODO
    forbid "TODO"
    message "Remove TODO."
}
"#;

    #[test]
    fn parse_definition_valid_source_sets_name() {
        // Arrange.
        let source = SAMPLE;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        assert_eq!(ast.name, "txt");
    }

    #[test]
    fn parse_definition_valid_source_sets_glob() {
        // Arrange.
        let source = SAMPLE;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        assert_eq!(ast.glob, "**/*.txt");
    }

    #[test]
    fn parse_definition_valid_rule_sets_severity() {
        // Arrange.
        let source = SAMPLE;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        assert_eq!(ast.rules[0].severity, Severity::Warn);
    }

    #[test]
    fn parse_definition_valid_rule_sets_id() {
        // Arrange.
        let source = SAMPLE;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        assert_eq!(ast.rules[0].id, "NO_TODO");
    }

    #[test]
    fn parse_definition_valid_rule_sets_literal() {
        // Arrange.
        let source = SAMPLE;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        assert_eq!(ast.rules[0].literal, "TODO");
    }

    #[test]
    fn parse_definition_valid_rule_unescapes_message() {
        // Arrange.
        let source = r#"source txt from "*.txt" { error R forbid "x" message "Say \"hi\"" }"#;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        assert_eq!(ast.rules[0].message, "Say \"hi\"");
    }

    #[test]
    fn parse_definition_invalid_severity_reports_exact_span() {
        // Arrange.
        let source = r#"source txt from "*.txt" { urgent R forbid "x" message "m" }"#;

        // Act.
        let err = parse_definition(source).unwrap_err();

        // Assert.
        assert_eq!(err.span, Span::new(26, 32));
    }

    #[test]
    fn parse_definition_missing_closing_brace_reports_eof_span() {
        // Arrange.
        let source = r#"source txt from "*.txt" {"#;

        // Act.
        let err = parse_definition(source).unwrap_err();

        // Assert.
        assert_eq!(err.span, Span::new(25, 25));
    }

    #[test]
    fn parse_definition_trailing_token_reports_exact_span() {
        // Arrange.
        let source = r#"source txt from "*.txt" {} extra"#;

        // Act.
        let err = parse_definition(source).unwrap_err();

        // Assert.
        assert_eq!(err.span, Span::new(27, 32));
    }

    #[test]
    fn parse_definition_lex_error_preserves_span() {
        // Arrange.
        let source = "source @";

        // Act.
        let err = parse_definition(source).unwrap_err();

        // Assert.
        assert_eq!(err.span, Span::new(7, 8));
    }
}
