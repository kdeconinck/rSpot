// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parser methods for token-sequence patterns and lookaround assertions.
use super::super::{BuiltinToken, DefParseError, PatternItemAst};
use super::Parser;
use crate::{DefToken, DefTokenKind, Span};

pub(super) fn is_pattern_clause_terminator(text: &str) -> bool {
    matches!(
        text,
        "match"
            | "where"
            | "excluding"
            | "report"
            | "message"
            | "why"
            | "ignore"
            | "preset"
            | "token"
            | "pattern"
            | "fact"
            | "warn"
            | "error"
            | "info"
    )
}

pub(super) fn is_top_level_pattern_terminator(text: &str) -> bool {
    matches!(text, "import" | "define" | "files" | "source" | "derive" | "test")
}

pub(super) fn pattern_item_from_ident(text: &str, span: Span) -> PatternItemAst {
    let kind = match text {
        "ident" => BuiltinToken::Ident,
        "int" => BuiltinToken::Int,
        "str" => BuiltinToken::Str,
        "doc_comment" => BuiltinToken::DocComment,
        "newline" => BuiltinToken::Newline,
        "parens" => BuiltinToken::Parens,
        "braces" => BuiltinToken::Braces,
        "brackets" => BuiltinToken::Brackets,
        _ => {
            return PatternItemAst::Named {
                name: text.to_string(),
                span,
            };
        }
    };

    PatternItemAst::Builtin { kind, span }
}

impl<'a> Parser<'a> {
    pub(super) fn parse_forbid_pattern(&mut self) -> Result<Vec<PatternItemAst>, DefParseError> {
        let first = self.parse_pattern_seq()?;

        if !self.peek().is_some_and(|token| token.kind == DefTokenKind::Pipe) {
            return Ok(first);
        }

        let mut branches = vec![collapse_seq(first)];

        while self.peek().is_some_and(|token| token.kind == DefTokenKind::Pipe) {
            self.expect_kind(DefTokenKind::Pipe, "'|'")?;

            branches.push(collapse_seq(self.parse_pattern_seq()?));
        }

        Ok(vec![PatternItemAst::Alt(branches)])
    }

    pub(super) fn parse_pattern_alt(&mut self) -> Result<PatternItemAst, DefParseError> {
        let first = self.parse_pattern_seq()?;
        let mut branches = vec![collapse_seq(first)];

        while self.peek().is_some_and(|token| token.kind == DefTokenKind::Pipe) {
            self.expect_kind(DefTokenKind::Pipe, "'|'")?;

            let next = self.parse_pattern_seq()?;

            branches.push(collapse_seq(next));
        }

        if branches.len() == 1 {
            Ok(branches.pop().expect("len == 1"))
        } else {
            Ok(PatternItemAst::Alt(branches))
        }
    }

    pub(super) fn parse_pattern_seq(&mut self) -> Result<Vec<PatternItemAst>, DefParseError> {
        let mut items = Vec::new();

        while let Some(item) = self.try_parse_pattern_rep()? {
            items.push(item);
        }

        if items.is_empty() {
            return Err(DefParseError::new(
                "expected a literal string or built-in token class",
                self.peek().map_or_else(|| self.eof_span(), |token| token.span),
            ));
        }

        Ok(items)
    }

    pub(super) fn try_parse_pattern_rep(&mut self) -> Result<Option<PatternItemAst>, DefParseError> {
        let Some(item) = self.try_parse_pattern_item()? else {
            return Ok(None);
        };

        let wrapped = match self.peek().map(|token| token.kind) {
            Some(DefTokenKind::Question) => {
                self.cursor += 1;

                PatternItemAst::Optional(Box::new(item))
            }
            Some(DefTokenKind::Star) => {
                self.cursor += 1;

                PatternItemAst::ZeroOrMore(Box::new(item))
            }
            Some(DefTokenKind::Plus) => {
                self.cursor += 1;

                PatternItemAst::OneOrMore(Box::new(item))
            }
            _ => item,
        };

        Ok(Some(wrapped))
    }

    pub(super) fn try_parse_pattern_item(&mut self) -> Result<Option<PatternItemAst>, DefParseError> {
        let Some(token) = self.peek().copied() else {
            return Ok(None);
        };

        if token.kind == DefTokenKind::OpenParen {
            self.cursor += 1;

            let inner = self.parse_pattern_alt()?;

            self.expect_kind(DefTokenKind::CloseParen, "')'")?;

            return Ok(Some(inner));
        }

        if token.kind == DefTokenKind::Ellipsis {
            self.cursor += 1;

            return Ok(Some(PatternItemAst::Ellipsis { span: token.span }));
        }

        if token.kind == DefTokenKind::String {
            let literal = self.expect_literal("a literal string to forbid")?;

            return Ok(Some(PatternItemAst::Literal(literal)));
        }

        if token.kind == DefTokenKind::Ident {
            return self.try_parse_pattern_ident(token);
        }

        Ok(None)
    }

    pub(super) fn try_parse_pattern_ident(&mut self, token: DefToken) -> Result<Option<PatternItemAst>, DefParseError> {
        if let Some(assertion) = self.try_parse_assertion(token)? {
            return Ok(Some(assertion));
        }

        let text = token.span.slice(self.source);

        if is_pattern_clause_terminator(text) || (self.in_top_level_pattern && is_top_level_pattern_terminator(text)) {
            return Ok(None);
        }

        if self
            .tokens
            .get(self.cursor + 1)
            .is_some_and(|next| next.kind == DefTokenKind::Colon)
        {
            self.cursor += 2;

            let Some(inner) = self.try_parse_pattern_rep()? else {
                return Err(DefParseError::new(
                    format!("expected a pattern item after '{text}:'"),
                    self.peek().map_or_else(|| self.eof_span(), |tok| tok.span),
                ));
            };

            return Ok(Some(PatternItemAst::Capture {
                name: text.to_string(),
                name_span: token.span,
                inner: Box::new(inner),
            }));
        }

        self.cursor += 1;

        Ok(Some(pattern_item_from_ident(text, token.span)))
    }

    /// Parses `[not] followed by <item>` and `[not] preceded by <item>` pattern assertions.
    pub(super) fn try_parse_assertion(&mut self, token: DefToken) -> Result<Option<PatternItemAst>, DefParseError> {
        let (negated, dir_word, is_lookbehind) = if self.peek_is_keyword("not") {
            if self.peek_at_is_keyword(1, "followed") && self.peek_at_is_keyword(2, "by") {
                (true, "not followed by", false)
            } else if self.peek_at_is_keyword(1, "preceded") && self.peek_at_is_keyword(2, "by") {
                (true, "not preceded by", true)
            } else {
                return Ok(None);
            }
        } else if self.peek_is_keyword("followed") && self.peek_at_is_keyword(1, "by") {
            (false, "followed by", false)
        } else if self.peek_is_keyword("preceded") && self.peek_at_is_keyword(1, "by") {
            (false, "preceded by", true)
        } else {
            return Ok(None);
        };

        self.cursor += if negated { 3 } else { 2 };

        let Some(inner) = self.try_parse_pattern_rep()? else {
            return Err(DefParseError::new(
                format!("expected a pattern item after '{dir_word}'"),
                self.peek().map_or_else(|| self.eof_span(), |tok| tok.span),
            ));
        };

        let inner = Box::new(inner);
        let item = if is_lookbehind {
            PatternItemAst::Lookbehind {
                negated,
                inner,
                span: token.span,
            }
        } else {
            PatternItemAst::Lookahead {
                negated,
                inner,
                span: token.span,
            }
        };

        Ok(Some(item))
    }
}

fn collapse_seq(mut items: Vec<PatternItemAst>) -> PatternItemAst {
    if items.len() == 1 {
        items.pop().expect("len == 1")
    } else {
        PatternItemAst::Seq(items)
    }
}
