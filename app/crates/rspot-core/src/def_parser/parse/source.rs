// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parser methods for top-level declarations, `source` blocks, facts, tokens, and ignore rules.
use super::super::presets;
use super::super::{
    CommentSpecAst, ComputedFieldAst, DefParseError, DefineDeclAst, FactDeclAst, FileSetDeclAst, InterpSpecAst,
    LiteralAst, PatternDeclAst, PatternItemAst, SourceAst, StringSpecAst, TokenDeclAst, TokenExprAst,
};

use super::{ParsedRule, Parser, SourceBody, unescape_char};
use crate::DefTokenKind;

impl<'a> Parser<'a> {
    pub(super) fn parse_import(&mut self) -> Result<LiteralAst, DefParseError> {
        self.expect_keyword("import")?;

        let path = self.expect_string("an import path string")?;

        if path.value.is_empty() {
            return Err(DefParseError::new("import path must not be empty", path.span));
        }

        if self.peek().is_some_and(|token| token.kind == DefTokenKind::Semicolon) {
            self.cursor += 1;
        }

        Ok(LiteralAst {
            value: path.value,
            span: path.span,
        })
    }

    pub(super) fn parse_define_decl(&mut self) -> Result<DefineDeclAst, DefParseError> {
        self.expect_keyword("define")?;

        let name_token = self.expect_kind(DefTokenKind::Ident, "a definition name")?;

        self.expect_kind(DefTokenKind::OpenParen, "'('")?;

        let params = self.parse_define_params()?;

        self.expect_kind(DefTokenKind::CloseParen, "')'")?;
        self.expect_kind(DefTokenKind::Equals, "'='")?;

        let body = self.parse_expr_or()?;

        Ok(DefineDeclAst {
            name: name_token.span.slice(self.source).to_string(),
            name_span: name_token.span,
            params,
            body,
        })
    }

    fn parse_define_params(&mut self) -> Result<Vec<LiteralAst>, DefParseError> {
        let mut params = Vec::new();

        while !self.peek().is_some_and(|token| token.kind == DefTokenKind::CloseParen) {
            let param_tok = self.expect_kind(DefTokenKind::Ident, "a parameter name")?;

            params.push(LiteralAst {
                value: param_tok.span.slice(self.source).to_string(),
                span: param_tok.span,
            });

            if !self.peek().is_some_and(|token| token.kind == DefTokenKind::Comma) {
                break;
            }

            self.cursor += 1;
        }

        Ok(params)
    }

    pub(super) fn parse_file_set_decl(&mut self) -> Result<FileSetDeclAst, DefParseError> {
        self.expect_keyword("files")?;

        let name_token = self.expect_kind(DefTokenKind::Ident, "a file set name")?;

        self.expect_kind(DefTokenKind::Equals, "'='")?;

        let includes = self.parse_string_list("a file glob string")?;
        let excludes = self.parse_optional_excludes()?;

        Ok(FileSetDeclAst {
            name: name_token.span.slice(self.source).to_string(),
            name_span: name_token.span,
            includes,
            excludes,
        })
    }

    pub(super) fn parse_source(&mut self) -> Result<SourceAst, DefParseError> {
        self.expect_keyword("source")?;

        let name_token = self.expect_kind(DefTokenKind::Ident, "a source name")?;

        self.expect_keyword("from")?;

        let (file_set, includes) = self.parse_source_target()?;
        let excludes = self.parse_optional_excludes()?;

        self.expect_kind(DefTokenKind::OpenBrace, "'{'")?;

        let mut body = SourceBody::default();
        let mut seen_presets = std::collections::BTreeSet::new();

        while let Some(token) = self.peek() {
            if token.kind == DefTokenKind::CloseBrace {
                break;
            }

            self.parse_source_item(&mut seen_presets, &mut body)?;
        }

        self.expect_kind(DefTokenKind::CloseBrace, "'}'")?;

        Ok(SourceAst {
            name: name_token.span.slice(self.source).to_string(),
            name_span: name_token.span,
            file_set,
            includes,
            excludes,
            presets: body.presets,
            comments: body.comments,
            comment_exceptions: body.comment_exceptions,
            strings: body.strings,
            interpolations: body.interpolations,
            token_decls: body.token_decls,
            pattern_decls: body.pattern_decls,
            fact_decls: body.fact_decls,
            rules: body.rules,
            fact_rules: body.fact_rules,
            unique_rules: body.unique_rules,
        })
    }

    fn parse_source_item<'b>(
        &mut self,
        seen_presets: &mut std::collections::BTreeSet<&'b str>,
        body: &mut SourceBody,
    ) -> Result<(), DefParseError>
    where
        'a: 'b,
    {
        if self.peek_is_keyword("preset") {
            return self.parse_preset_directive(seen_presets, body);
        }

        if self.peek_is_keyword("ignore") {
            return self.parse_ignore(body);
        }

        if self.peek_is_keyword("token") {
            body.token_decls.push(self.parse_token_decl()?);

            return Ok(());
        }

        if self.peek_is_keyword("pattern") {
            body.pattern_decls.push(self.parse_pattern_decl()?);

            return Ok(());
        }

        if self.peek_is_keyword("fact") {
            body.fact_decls.push(self.parse_fact_decl()?);

            return Ok(());
        }

        match self.parse_rule()? {
            ParsedRule::Pattern(rule) => body.rules.push(rule),
            ParsedRule::Fact(rule) => body.fact_rules.push(rule),
            ParsedRule::Unique(rule) => body.unique_rules.push(rule),
        }

        Ok(())
    }

    pub(super) fn parse_source_target(&mut self) -> Result<(Option<LiteralAst>, Vec<String>), DefParseError> {
        if self.peek().is_some_and(|token| token.kind == DefTokenKind::Ident) {
            let set_token = self.expect_kind(DefTokenKind::Ident, "a file set name")?;
            let set_ref = LiteralAst {
                value: set_token.span.slice(self.source).to_string(),
                span: set_token.span,
            };

            return Ok((Some(set_ref), Vec::new()));
        }

        Ok((None, self.parse_string_list("a file glob string")?))
    }

    pub(super) fn parse_preset_directive<'b>(
        &mut self,
        seen_presets: &mut std::collections::BTreeSet<&'b str>,
        body: &mut SourceBody,
    ) -> Result<(), DefParseError>
    where
        'a: 'b,
    {
        self.expect_keyword("preset")?;

        let name = self.expect_kind(DefTokenKind::Ident, "a language preset name")?;
        let text = name.span.slice(self.source);

        if !seen_presets.insert(text) {
            return Err(DefParseError::new(format!("duplicate preset '{text}'"), name.span));
        }

        body.presets.push(text.to_string());
        let preset = presets::expand(text, name.span)?;

        body.comments.extend(preset.comments);
        body.strings.extend(preset.strings);
        body.interpolations.extend(preset.interpolations);
        body.pattern_decls.extend(preset.pattern_decls);

        Ok(())
    }

    pub(super) fn parse_fact_decl(&mut self) -> Result<FactDeclAst, DefParseError> {
        self.expect_keyword("fact")?;

        let name_token = self.expect_kind(DefTokenKind::Ident, "a fact name")?;
        let (per_file, pattern, inner_match) = if self.peek_is_keyword("per") {
            self.cursor += 1;
            self.expect_keyword("file")?;
            (true, Vec::new(), None)
        } else if self.peek_is_keyword("match") {
            self.cursor += 1;

            let pattern = self.parse_forbid_pattern()?;
            let inner_match = self.parse_optional_inner_match()?;
            (false, pattern, inner_match)
        } else {
            let span = self.peek().map_or_else(|| self.eof_span(), |token| token.span);

            return Err(DefParseError::new("expected 'match' or 'per'", span));
        };

        let computed = self.parse_optional_computed_fields()?;

        Ok(FactDeclAst {
            name: name_token.span.slice(self.source).to_string(),
            name_span: name_token.span,
            per_file,
            pattern,
            inner_match,
            computed,
        })
    }

    pub(super) fn parse_optional_computed_fields(&mut self) -> Result<Vec<ComputedFieldAst>, DefParseError> {
        if !self.peek().is_some_and(|token| token.kind == DefTokenKind::OpenBrace) {
            return Ok(Vec::new());
        }

        self.expect_kind(DefTokenKind::OpenBrace, "'{'")?;

        let mut fields = Vec::new();

        while let Some(token) = self.peek() {
            if token.kind == DefTokenKind::CloseBrace {
                break;
            }

            let field_tok = self.expect_kind(DefTokenKind::Ident, "a computed field name")?;

            self.expect_kind(DefTokenKind::Equals, "'='")?;

            let expr = self.parse_expr_or()?;

            fields.push(ComputedFieldAst {
                name: field_tok.span.slice(self.source).to_string(),
                name_span: field_tok.span,
                expr,
            });
        }

        self.expect_kind(DefTokenKind::CloseBrace, "'}'")?;

        Ok(fields)
    }

    pub(super) fn parse_optional_inner_match(&mut self) -> Result<Option<Vec<PatternItemAst>>, DefParseError> {
        if !self.peek_is_keyword("match") {
            return Ok(None);
        }

        self.expect_keyword("match")?;
        self.expect_kind(DefTokenKind::OpenParen, "'('")?;

        let sub = self.parse_pattern_alt()?;

        self.expect_kind(DefTokenKind::CloseParen, "')'")?;

        Ok(Some(match sub {
            PatternItemAst::Seq(items) => items,
            other => vec![other],
        }))
    }

    pub(super) fn parse_top_level_pattern_decl(&mut self) -> Result<PatternDeclAst, DefParseError> {
        let prev = self.in_top_level_pattern;

        self.in_top_level_pattern = true;
        let result = self.parse_pattern_decl();

        self.in_top_level_pattern = prev;

        result
    }

    pub(super) fn parse_pattern_decl(&mut self) -> Result<PatternDeclAst, DefParseError> {
        self.expect_keyword("pattern")?;

        let name_token = self.expect_kind(DefTokenKind::Ident, "a pattern name")?;

        self.expect_kind(DefTokenKind::Equals, "'='")?;

        let body = self.parse_pattern_alt()?;

        Ok(PatternDeclAst {
            name: name_token.span.slice(self.source).to_string(),
            name_span: name_token.span,
            body,
        })
    }

    pub(super) fn parse_token_decl(&mut self) -> Result<TokenDeclAst, DefParseError> {
        self.expect_keyword("token")?;

        let name_token = self.expect_kind(DefTokenKind::Ident, "a token name")?;

        self.expect_kind(DefTokenKind::Equals, "'='")?;

        let expr = self.parse_token_alt()?;

        Ok(TokenDeclAst {
            name: name_token.span.slice(self.source).to_string(),
            name_span: name_token.span,
            expr,
        })
    }

    pub(super) fn parse_token_alt(&mut self) -> Result<TokenExprAst, DefParseError> {
        let mut branches = vec![self.parse_token_seq()?];

        while self.peek().is_some_and(|token| token.kind == DefTokenKind::Pipe) {
            self.expect_kind(DefTokenKind::Pipe, "'|'")?;

            branches.push(self.parse_token_seq()?);
        }

        if branches.len() == 1 {
            Ok(branches.pop().expect("len == 1"))
        } else {
            Ok(TokenExprAst::Alt(branches))
        }
    }

    pub(super) fn parse_token_seq(&mut self) -> Result<TokenExprAst, DefParseError> {
        let mut items = vec![self.parse_token_rep()?];

        while self.starts_token_atom() {
            items.push(self.parse_token_rep()?);
        }

        if items.len() == 1 {
            Ok(items.pop().expect("len == 1"))
        } else {
            Ok(TokenExprAst::Seq(items))
        }
    }

    pub(super) fn starts_token_atom(&self) -> bool {
        self.peek().is_some_and(|token| {
            matches!(
                token.kind,
                DefTokenKind::Char | DefTokenKind::String | DefTokenKind::OpenParen | DefTokenKind::Tilde
            )
        })
    }

    pub(super) fn parse_token_rep(&mut self) -> Result<TokenExprAst, DefParseError> {
        let atom = self.parse_token_atom()?;

        match self.peek().map(|token| token.kind) {
            Some(DefTokenKind::Question) => {
                self.cursor += 1;

                Ok(TokenExprAst::Optional(Box::new(atom)))
            }
            Some(DefTokenKind::Star) => {
                self.cursor += 1;

                Ok(TokenExprAst::ZeroOrMore(Box::new(atom)))
            }
            Some(DefTokenKind::Plus) => {
                self.cursor += 1;

                Ok(TokenExprAst::OneOrMore(Box::new(atom)))
            }
            _ => Ok(atom),
        }
    }

    pub(super) fn parse_token_atom(&mut self) -> Result<TokenExprAst, DefParseError> {
        let Some(token) = self.peek().copied() else {
            return Err(DefParseError::new(
                "expected a token pattern expression, found end of input",
                self.eof_span(),
            ));
        };

        match token.kind {
            DefTokenKind::OpenParen => self.parse_grouped_token_atom(),
            DefTokenKind::Tilde => self.parse_negated_token_atom(token.span),
            DefTokenKind::Char => self.parse_char_or_range(),
            DefTokenKind::String => self.parse_string_token_atom(),
            _ => Err(DefParseError::new(
                format!(
                    "expected a token pattern expression, found '{}'",
                    token.span.slice(self.source)
                ),
                token.span,
            )),
        }
    }

    fn parse_grouped_token_atom(&mut self) -> Result<TokenExprAst, DefParseError> {
        self.cursor += 1;

        let inner = self.parse_token_alt()?;

        self.expect_kind(DefTokenKind::CloseParen, "')'")?;

        Ok(inner)
    }

    fn parse_negated_token_atom(&mut self, start_span: crate::Span) -> Result<TokenExprAst, DefParseError> {
        self.cursor += 1;

        let inner = self.parse_token_atom()?;
        let end_span = self.tokens[self.cursor - 1].span;

        Ok(TokenExprAst::Negated {
            inner: Box::new(inner),
            span: start_span.merge(end_span),
        })
    }

    fn parse_string_token_atom(&mut self) -> Result<TokenExprAst, DefParseError> {
        let lit = self.expect_literal("a string literal")?;

        Ok(TokenExprAst::Literal {
            value: lit.value,
            span: lit.span,
        })
    }

    pub(super) fn parse_char_or_range(&mut self) -> Result<TokenExprAst, DefParseError> {
        let start_tok = self.expect_kind(DefTokenKind::Char, "a character literal")?;
        let start = unescape_char(start_tok.span.slice(self.source), start_tok.span)?;

        if self.peek().is_some_and(|token| token.kind == DefTokenKind::DotDot) {
            self.cursor += 1;

            let end_tok = self.expect_kind(DefTokenKind::Char, "a character literal")?;
            let end = unescape_char(end_tok.span.slice(self.source), end_tok.span)?;

            return Ok(TokenExprAst::Range {
                start,
                end,
                span: start_tok.span.merge(end_tok.span),
            });
        }

        Ok(TokenExprAst::Char {
            ch: start,
            span: start_tok.span,
        })
    }

    pub(super) fn parse_ignore(&mut self, body: &mut SourceBody) -> Result<(), DefParseError> {
        self.expect_keyword("ignore")?;

        let target = self.expect_kind(DefTokenKind::Ident, "'comments' or 'strings'")?;

        match target.span.slice(self.source) {
            "comments" => self.parse_ignore_comments(&mut body.comments, &mut body.comment_exceptions),
            "strings" => self.parse_ignore_strings(&mut body.strings, &mut body.interpolations),
            other => Err(DefParseError::new(
                format!("expected 'comments' or 'strings', found '{other}'"),
                target.span,
            )),
        }
    }

    fn parse_ignore_comments(
        &mut self,
        comments: &mut Vec<CommentSpecAst>,
        exceptions: &mut Vec<CommentSpecAst>,
    ) -> Result<(), DefParseError> {
        comments.push(self.parse_comment_spec()?);

        while self.peek().is_some_and(|token| token.kind == DefTokenKind::Comma) {
            self.expect_kind(DefTokenKind::Comma, "','")?;

            comments.push(self.parse_comment_spec()?);
        }

        if !self.peek_is_keyword("except") {
            return Ok(());
        }

        self.expect_keyword("except")?;

        exceptions.push(self.parse_comment_spec()?);

        while self.peek().is_some_and(|token| token.kind == DefTokenKind::Comma) {
            self.expect_kind(DefTokenKind::Comma, "','")?;

            exceptions.push(self.parse_comment_spec()?);
        }

        Ok(())
    }

    fn parse_ignore_strings(
        &mut self,
        strings: &mut Vec<StringSpecAst>,
        interpolations: &mut Vec<InterpSpecAst>,
    ) -> Result<(), DefParseError> {
        strings.push(self.parse_string_spec()?);

        while self.peek().is_some_and(|token| token.kind == DefTokenKind::Comma) {
            self.expect_kind(DefTokenKind::Comma, "','")?;

            strings.push(self.parse_string_spec()?);
        }

        if !self.peek_is_keyword("except") {
            return Ok(());
        }

        self.expect_keyword("except")?;

        interpolations.push(self.parse_interp_spec()?);

        while self.peek().is_some_and(|token| token.kind == DefTokenKind::Comma) {
            self.expect_kind(DefTokenKind::Comma, "','")?;

            interpolations.push(self.parse_interp_spec()?);
        }

        Ok(())
    }

    pub(super) fn parse_interp_spec(&mut self) -> Result<InterpSpecAst, DefParseError> {
        let prefix = self.expect_literal("an interpolated string prefix")?;

        self.expect_kind(DefTokenKind::DotDot, "'..'")?;

        let expr_open = self.expect_literal("an interpolation opening delimiter")?;

        Ok(InterpSpecAst { prefix, expr_open })
    }

    pub(super) fn parse_comment_spec(&mut self) -> Result<CommentSpecAst, DefParseError> {
        let start = self.expect_literal("a comment marker string")?;

        if self.peek().is_some_and(|token| token.kind == DefTokenKind::DotDot) {
            self.expect_kind(DefTokenKind::DotDot, "'..'")?;

            let end = self.expect_literal("a closing comment marker string")?;

            return Ok(CommentSpecAst::Block { start, end });
        }

        Ok(CommentSpecAst::Line { prefix: start })
    }

    pub(super) fn parse_string_spec(&mut self) -> Result<StringSpecAst, DefParseError> {
        let start = self.expect_literal("a string delimiter")?;

        if self.peek().is_some_and(|token| token.kind == DefTokenKind::DotDot) {
            self.expect_kind(DefTokenKind::DotDot, "'..'")?;

            let end = self.expect_literal("a closing string delimiter")?;

            return Ok(StringSpecAst { start, end: Some(end) });
        }

        Ok(StringSpecAst { start, end: None })
    }
}
