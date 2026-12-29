// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Hand-written recursive-descent parser for `.rspot` definition files.
use super::dedent::dedent_triple_string;
use super::{
    BuiltinToken, CmpOp, CommentSpecAst, ComputedFieldAst, CrossFactQueryAst, DefParseError, DefineDeclAst,
    DefinitionAst, DeriveRuleAst, DerivedJoinKind, DerivedKeyPairAst, ExprAst, FactDeclAst, FactRefAst, FactRuleAst,
    FileSetDeclAst, GroupRuleAst, InterpSpecAst, JoinExemptionAst, JoinKind, JoinRelation, JoinRuleAst, LiteralAst,
    MultiTestAst, PatternDeclAst, PatternItemAst, QuantifierKind, QueryRuleAst, RequireAnyRuleAst, RuleAst, SourceAst,
    StringMethod, StringSpecAst, TestAst, TestExpectAst, TestFileAst, TokenDeclAst, TokenExprAst, UniqueRuleAst,
};
use crate::{DefToken, DefTokenKind, Severity, Span, lex_definition};

/// Parses a `.rspot` definition and returns its `source` block.
pub fn parse_definition(source: &str) -> Result<SourceAst, DefParseError> {
    let file = parse_definition_file(source)?;
    file.source
        .ok_or_else(|| DefParseError::new("expected a local source block", Span::new(0, 0)))
}

/// Parses a complete `.rspot` file containing imports, `source` blocks, joins, and `test` blocks.
pub fn parse_definition_file(source: &str) -> Result<DefinitionAst, DefParseError> {
    let tokens = lex_definition(source)?;
    let mut parser = Parser::new(source, &tokens);
    let mut imports = Vec::new();
    let mut defines = Vec::new();
    let mut file_sets = Vec::new();
    let mut sources = Vec::new();
    let mut derive_rules = Vec::new();
    let mut join_rules = Vec::new();
    let mut group_rules = Vec::new();
    let mut query_rules = Vec::new();
    let mut require_any_rules = Vec::new();
    let mut tests = Vec::new();
    let mut multi_tests = Vec::new();

    while let Some(token) = parser.peek() {
        if token.kind != DefTokenKind::Ident {
            break;
        }

        match token.span.slice(source) {
            "import" => imports.push(parser.parse_import()?),
            "define" => defines.push(parser.parse_define_decl()?),
            "files" => file_sets.push(parser.parse_file_set_decl()?),
            "source" => sources.push(parser.parse_source()?),
            "derive" => derive_rules.push(parser.parse_derive_rule()?),
            "error" | "warn" | "info" => {
                if parser.peek_at_is_keyword(2, "group") {
                    group_rules.push(parser.parse_group_rule()?);
                } else if parser.peek_at_is_keyword(2, "for") {
                    query_rules.push(parser.parse_query_rule()?);
                } else if parser.peek_at_is_keyword(2, "require") && parser.peek_at_is_keyword(3, "any") {
                    require_any_rules.push(parser.parse_require_any_rule()?);
                } else {
                    join_rules.push(parser.parse_join_rule()?);
                }
            }
            "test" => match parser.parse_test()? {
                ParsedTest::Single(test) => tests.push(test),
                ParsedTest::Multi(test) => multi_tests.push(test),
            },
            _ => break,
        }
    }

    parser.expect_eof()?;
    if imports.is_empty() && defines.is_empty() && file_sets.is_empty() && sources.is_empty() {
        return Err(DefParseError::new(
            "expected 'source', 'define', 'files', or 'import'",
            parser.eof_span(),
        ));
    }
    let mut sources = sources.into_iter();

    Ok(DefinitionAst {
        imports,
        defines,
        file_sets,
        source: sources.next(),
        extra_sources: sources.collect(),
        derive_rules,
        join_rules,
        group_rules,
        query_rules,
        require_any_rules,
        tests,
        multi_tests,
    })
}

enum ParsedTest {
    Single(TestAst),
    Multi(MultiTestAst),
}

struct ParsedString {
    value: String,
    span: Span,
}

enum ParsedRule {
    Pattern(RuleAst),
    Fact(FactRuleAst),
    Unique(UniqueRuleAst),
}

#[derive(Default)]
struct SourceBody {
    presets: Vec<String>,
    comments: Vec<CommentSpecAst>,
    strings: Vec<StringSpecAst>,
    interpolations: Vec<InterpSpecAst>,
    token_decls: Vec<TokenDeclAst>,
    pattern_decls: Vec<PatternDeclAst>,
    fact_decls: Vec<FactDeclAst>,
    rules: Vec<RuleAst>,
    fact_rules: Vec<FactRuleAst>,
    unique_rules: Vec<UniqueRuleAst>,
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

    fn parse_import(&mut self) -> Result<LiteralAst, DefParseError> {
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

    fn parse_define_decl(&mut self) -> Result<DefineDeclAst, DefParseError> {
        self.expect_keyword("define")?;
        let name_token = self.expect_kind(DefTokenKind::Ident, "a definition name")?;
        self.expect_kind(DefTokenKind::OpenParen, "'('")?;
        let mut params = Vec::new();

        if !self.peek().is_some_and(|token| token.kind == DefTokenKind::CloseParen) {
            loop {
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
        }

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

    fn parse_file_set_decl(&mut self) -> Result<FileSetDeclAst, DefParseError> {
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

    fn parse_source(&mut self) -> Result<SourceAst, DefParseError> {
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

            if self.peek_is_keyword("preset") {
                self.parse_preset_directive(&mut seen_presets, &mut body)?;
                continue;
            }

            if self.peek_is_keyword("ignore") {
                self.parse_ignore(&mut body.comments, &mut body.strings, &mut body.interpolations)?;
                continue;
            }

            if self.peek_is_keyword("token") {
                body.token_decls.push(self.parse_token_decl()?);
                continue;
            }

            if self.peek_is_keyword("pattern") {
                body.pattern_decls.push(self.parse_pattern_decl()?);
                continue;
            }

            if self.peek_is_keyword("fact") {
                body.fact_decls.push(self.parse_fact_decl()?);
                continue;
            }

            match self.parse_rule()? {
                ParsedRule::Pattern(rule) => body.rules.push(rule),
                ParsedRule::Fact(rule) => body.fact_rules.push(rule),
                ParsedRule::Unique(rule) => body.unique_rules.push(rule),
            }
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

    fn parse_source_target(&mut self) -> Result<(Option<LiteralAst>, Vec<String>), DefParseError> {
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

    fn parse_preset_directive<'b>(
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
        let preset = super::presets::expand(text, name.span)?;
        body.comments.extend(preset.comments);
        body.strings.extend(preset.strings);
        body.interpolations.extend(preset.interpolations);
        body.pattern_decls.extend(preset.pattern_decls);

        Ok(())
    }

    fn parse_fact_decl(&mut self) -> Result<FactDeclAst, DefParseError> {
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

    fn parse_optional_computed_fields(&mut self) -> Result<Vec<ComputedFieldAst>, DefParseError> {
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

    fn parse_optional_inner_match(&mut self) -> Result<Option<Vec<PatternItemAst>>, DefParseError> {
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

    fn parse_pattern_decl(&mut self) -> Result<PatternDeclAst, DefParseError> {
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

    fn parse_token_decl(&mut self) -> Result<TokenDeclAst, DefParseError> {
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

    fn parse_token_alt(&mut self) -> Result<TokenExprAst, DefParseError> {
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

    fn parse_token_seq(&mut self) -> Result<TokenExprAst, DefParseError> {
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

    fn starts_token_atom(&self) -> bool {
        self.peek().is_some_and(|token| {
            matches!(
                token.kind,
                DefTokenKind::Char | DefTokenKind::String | DefTokenKind::OpenParen | DefTokenKind::Tilde
            )
        })
    }

    fn parse_token_rep(&mut self) -> Result<TokenExprAst, DefParseError> {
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

    fn parse_token_atom(&mut self) -> Result<TokenExprAst, DefParseError> {
        let Some(token) = self.peek().copied() else {
            return Err(DefParseError::new(
                "expected a token pattern expression, found end of input",
                self.eof_span(),
            ));
        };

        match token.kind {
            DefTokenKind::OpenParen => {
                self.cursor += 1;
                let inner = self.parse_token_alt()?;
                self.expect_kind(DefTokenKind::CloseParen, "')'")?;

                Ok(inner)
            }
            DefTokenKind::Tilde => {
                self.cursor += 1;
                let inner = self.parse_token_atom()?;
                let end_span = self.tokens[self.cursor - 1].span;

                Ok(TokenExprAst::Negated {
                    inner: Box::new(inner),
                    span: token.span.merge(end_span),
                })
            }
            DefTokenKind::Char => self.parse_char_or_range(),
            DefTokenKind::String => {
                let lit = self.expect_literal("a string literal")?;

                Ok(TokenExprAst::Literal {
                    value: lit.value,
                    span: lit.span,
                })
            }
            _ => Err(DefParseError::new(
                format!(
                    "expected a token pattern expression, found '{}'",
                    token.span.slice(self.source)
                ),
                token.span,
            )),
        }
    }

    fn parse_char_or_range(&mut self) -> Result<TokenExprAst, DefParseError> {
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

    fn parse_ignore(
        &mut self,
        comments: &mut Vec<CommentSpecAst>,
        strings: &mut Vec<StringSpecAst>,
        interpolations: &mut Vec<InterpSpecAst>,
    ) -> Result<(), DefParseError> {
        self.expect_keyword("ignore")?;
        let target = self.expect_kind(DefTokenKind::Ident, "'comments' or 'strings'")?;

        match target.span.slice(self.source) {
            "comments" => {
                comments.push(self.parse_comment_spec()?);

                while self.peek().is_some_and(|token| token.kind == DefTokenKind::Comma) {
                    self.expect_kind(DefTokenKind::Comma, "','")?;
                    comments.push(self.parse_comment_spec()?);
                }

                Ok(())
            }
            "strings" => {
                strings.push(self.parse_string_spec()?);

                while self.peek().is_some_and(|token| token.kind == DefTokenKind::Comma) {
                    self.expect_kind(DefTokenKind::Comma, "','")?;
                    strings.push(self.parse_string_spec()?);
                }

                if self.peek_is_keyword("except") {
                    self.expect_keyword("except")?;
                    interpolations.push(self.parse_interp_spec()?);

                    while self.peek().is_some_and(|token| token.kind == DefTokenKind::Comma) {
                        self.expect_kind(DefTokenKind::Comma, "','")?;
                        interpolations.push(self.parse_interp_spec()?);
                    }
                }

                Ok(())
            }
            other => Err(DefParseError::new(
                format!("expected 'comments' or 'strings', found '{other}'"),
                target.span,
            )),
        }
    }

    fn parse_interp_spec(&mut self) -> Result<InterpSpecAst, DefParseError> {
        let prefix = self.expect_literal("an interpolated string prefix")?;
        self.expect_kind(DefTokenKind::DotDot, "'..'")?;
        let expr_open = self.expect_literal("an interpolation opening delimiter")?;

        Ok(InterpSpecAst { prefix, expr_open })
    }

    fn parse_comment_spec(&mut self) -> Result<CommentSpecAst, DefParseError> {
        let start = self.expect_literal("a comment marker string")?;

        if self.peek().is_some_and(|token| token.kind == DefTokenKind::DotDot) {
            self.expect_kind(DefTokenKind::DotDot, "'..'")?;
            let end = self.expect_literal("a closing comment marker string")?;

            return Ok(CommentSpecAst::Block { start, end });
        }

        Ok(CommentSpecAst::Line { prefix: start })
    }

    fn parse_string_spec(&mut self) -> Result<StringSpecAst, DefParseError> {
        let start = self.expect_literal("a string delimiter")?;

        if self.peek().is_some_and(|token| token.kind == DefTokenKind::DotDot) {
            self.expect_kind(DefTokenKind::DotDot, "'..'")?;
            let end = self.expect_literal("a closing string delimiter")?;

            return Ok(StringSpecAst { start, end: Some(end) });
        }

        Ok(StringSpecAst { start, end: None })
    }

    fn expect_literal(&mut self, label: &str) -> Result<LiteralAst, DefParseError> {
        let parsed = self.expect_string(label)?;

        Ok(LiteralAst {
            value: parsed.value,
            span: parsed.span,
        })
    }

    fn parse_string_list(&mut self, label: &str) -> Result<Vec<String>, DefParseError> {
        let mut items = vec![self.expect_string(label)?.value];

        while self.peek().is_some_and(|token| token.kind == DefTokenKind::Comma) {
            self.expect_kind(DefTokenKind::Comma, "','")?;
            items.push(self.expect_string(label)?.value);
        }

        Ok(items)
    }

    fn parse_derive_rule(&mut self) -> Result<DeriveRuleAst, DefParseError> {
        self.expect_keyword("derive")?;
        let output = self.parse_fact_ref()?;
        self.expect_keyword("from")?;
        let left = self.parse_fact_ref()?;

        if self.peek_is_keyword("union") {
            let mut unions = Vec::new();
            while self.peek_is_keyword("union") {
                self.expect_keyword("union")?;
                unions.push(self.parse_fact_ref()?);
            }
            let filter = self.parse_optional_where()?;
            let computed = self.parse_optional_computed_fields()?;

            return Ok(DeriveRuleAst {
                output,
                right: left.clone(),
                alias: String::new(),
                alias_span: left.span,
                left,
                kind: DerivedJoinKind::Union,
                on: Vec::new(),
                max_depth: None,
                unions,
                filter,
                computed,
            });
        }

        let (kind, right) = if self.peek_is_keyword("transitive") {
            self.expect_keyword("transitive")?;
            (DerivedJoinKind::Transitive, left.clone())
        } else if self.peek_is_keyword("left") {
            self.expect_keyword("left")?;
            self.expect_keyword("join")?;
            (DerivedJoinKind::Left, self.parse_fact_ref()?)
        } else {
            self.expect_keyword("join")?;
            (DerivedJoinKind::Inner, self.parse_fact_ref()?)
        };

        let mut alias = if self.peek_is_keyword("as") {
            Some(self.parse_derive_alias()?)
        } else {
            None
        };

        self.expect_keyword("on")?;
        let on = self.parse_key_pair_list()?;

        if kind == DerivedJoinKind::Transitive && alias.is_none() && self.peek_is_keyword("as") {
            alias = Some(self.parse_derive_alias()?);
        }

        let (alias, alias_span) = alias.unwrap_or_else(|| ("right".to_string(), right.span));
        let max_depth = self.parse_optional_max_depth(kind)?;
        let filter = self.parse_optional_where()?;
        let computed = self.parse_optional_computed_fields()?;

        Ok(DeriveRuleAst {
            output,
            left,
            kind,
            right,
            alias,
            alias_span,
            on,
            max_depth,
            unions: Vec::new(),
            filter,
            computed,
        })
    }

    fn parse_derive_alias(&mut self) -> Result<(String, Span), DefParseError> {
        self.expect_keyword("as")?;
        let alias_tok = self.expect_kind(DefTokenKind::Ident, "an alias name")?;
        Ok((alias_tok.span.slice(self.source).to_string(), alias_tok.span))
    }

    fn parse_optional_max_depth(&mut self, kind: DerivedJoinKind) -> Result<Option<u32>, DefParseError> {
        if !self.peek_is_keyword("max") {
            return Ok(None);
        }

        let max_span = self.expect_keyword("max")?;
        if kind != DerivedJoinKind::Transitive {
            return Err(DefParseError::new(
                "'max depth' can only be used on 'transitive' derive rules",
                max_span,
            ));
        }

        self.expect_keyword("depth")?;
        let token = self.expect_kind(DefTokenKind::Number, "a positive integer max depth")?;
        let raw = token.span.slice(self.source);
        let value = raw
            .parse::<i64>()
            .map_err(|_| DefParseError::new(format!("invalid max depth '{raw}'"), token.span))?;

        if value < 1 {
            return Err(DefParseError::new(
                format!("max depth must be at least 1, got '{raw}'"),
                token.span,
            ));
        }

        let depth =
            u32::try_from(value).map_err(|_| DefParseError::new(format!("invalid max depth '{raw}'"), token.span))?;

        Ok(Some(depth))
    }

    fn parse_key_pair_list(&mut self) -> Result<Vec<DerivedKeyPairAst>, DefParseError> {
        self.expect_kind(DefTokenKind::OpenParen, "'('")?;
        let mut pairs = vec![self.parse_key_pair()?];

        while self.peek().is_some_and(|token| token.kind == DefTokenKind::Comma) {
            self.expect_kind(DefTokenKind::Comma, "','")?;
            pairs.push(self.parse_key_pair()?);
        }

        self.expect_kind(DefTokenKind::CloseParen, "')'")?;

        Ok(pairs)
    }

    fn parse_key_pair(&mut self) -> Result<DerivedKeyPairAst, DefParseError> {
        let left = self.parse_dotted_key()?;
        let right = if self.peek().is_some_and(|token| token.kind == DefTokenKind::EqEq) {
            self.cursor += 1;
            self.parse_dotted_key()?
        } else {
            left.clone()
        };

        Ok(DerivedKeyPairAst { left, right })
    }

    fn parse_require_any_rule(&mut self) -> Result<RequireAnyRuleAst, DefParseError> {
        let severity = self.parse_severity()?;
        let id_token = self.expect_kind(DefTokenKind::Ident, "a rule identifier")?;
        self.expect_keyword("require")?;
        self.expect_keyword("any")?;
        let target = self.parse_fact_ref()?;
        let (message, why) = self.parse_message_and_why()?;
        let tags = self.parse_optional_tags()?;

        Ok(RequireAnyRuleAst {
            severity,
            id: id_token.span.slice(self.source).to_string(),
            id_span: id_token.span,
            target,
            message,
            why,
            tags,
        })
    }

    fn parse_query_rule(&mut self) -> Result<QueryRuleAst, DefParseError> {
        let severity = self.parse_severity()?;
        let id_token = self.expect_kind(DefTokenKind::Ident, "a rule identifier")?;
        self.expect_keyword("for")?;
        self.expect_keyword("each")?;
        let var_tok = self.expect_kind(DefTokenKind::Ident, "a loop variable name")?;
        self.expect_keyword("in")?;
        let target = self.parse_fact_ref()?;
        let filter = self.parse_optional_where()?;
        let (message, why) = self.parse_message_and_why()?;
        let tags = self.parse_optional_tags()?;

        Ok(QueryRuleAst {
            severity,
            id: id_token.span.slice(self.source).to_string(),
            id_span: id_token.span,
            var: var_tok.span.slice(self.source).to_string(),
            target,
            filter,
            message,
            why,
            tags,
        })
    }

    fn parse_group_rule(&mut self) -> Result<GroupRuleAst, DefParseError> {
        let severity = self.parse_severity()?;
        let id_token = self.expect_kind(DefTokenKind::Ident, "a group rule identifier")?;
        self.expect_keyword("group")?;
        let target = self.parse_fact_ref()?;
        self.expect_keyword("by")?;
        let by = self.parse_dotted_key_list()?;
        self.expect_keyword("where")?;
        let filter = self.parse_expr_or()?;
        let (message, why) = self.parse_message_and_why()?;
        let tags = self.parse_optional_tags()?;

        Ok(GroupRuleAst {
            severity,
            id: id_token.span.slice(self.source).to_string(),
            id_span: id_token.span,
            target,
            by,
            filter,
            message,
            why,
            tags,
        })
    }

    fn parse_join_rule(&mut self) -> Result<JoinRuleAst, DefParseError> {
        let severity = self.parse_severity()?;
        let id_token = self.expect_kind(DefTokenKind::Ident, "a join rule identifier")?;
        let kind = if self.peek_is_keyword("require") {
            self.expect_keyword("require")?;
            JoinKind::Require
        } else if self.peek_is_keyword("forbid") {
            self.expect_keyword("forbid")?;
            JoinKind::Forbid
        } else {
            return Err(DefParseError::new(
                "expected 'require' or 'forbid' in join rule",
                self.peek().map_or_else(|| self.eof_span(), |tok| tok.span),
            ));
        };

        let left = self.parse_fact_ref()?;
        let (relation, right, on) = self.parse_join_relation()?;
        let exemptions = self.parse_join_exemptions()?;
        let (message, why) = self.parse_message_and_why()?;
        let tags = self.parse_optional_tags()?;

        Ok(JoinRuleAst {
            severity,
            id: id_token.span.slice(self.source).to_string(),
            id_span: id_token.span,
            kind,
            left,
            right,
            on,
            relation,
            exemptions,
            message,
            why,
            tags,
        })
    }

    fn parse_join_relation(&mut self) -> Result<(JoinRelation, FactRefAst, Vec<LiteralAst>), DefParseError> {
        if self.peek_is_keyword("within") {
            self.expect_keyword("within")?;

            return Ok((JoinRelation::Within, self.parse_fact_ref()?, Vec::new()));
        }

        if self.peek_is_keyword("before") {
            self.expect_keyword("before")?;

            return Ok((JoinRelation::Before, self.parse_fact_ref()?, Vec::new()));
        }

        if self.peek_is_keyword("after") {
            self.expect_keyword("after")?;

            return Ok((JoinRelation::After, self.parse_fact_ref()?, Vec::new()));
        }

        if self.peek_is_keyword("same") {
            self.expect_keyword("same")?;
            self.expect_keyword("line")?;
            self.expect_keyword("as")?;

            return Ok((JoinRelation::SameLine, self.parse_fact_ref()?, Vec::new()));
        }

        if self.peek_is_keyword("adjacent") {
            self.expect_keyword("adjacent")?;
            self.expect_keyword("to")?;

            return Ok((JoinRelation::Adjacent, self.parse_fact_ref()?, Vec::new()));
        }

        self.expect_keyword("matching")?;
        let right = self.parse_fact_ref()?;
        self.expect_keyword("on")?;

        Ok((JoinRelation::Matching, right, self.parse_dotted_key_list()?))
    }

    fn parse_cross_fact_query(&mut self) -> Result<CrossFactQueryAst, DefParseError> {
        let (relation, target) = if self.peek_is_keyword("within") {
            self.expect_keyword("within")?;
            (JoinRelation::Within, self.parse_fact_ref()?)
        } else if self.peek_is_keyword("before") {
            self.expect_keyword("before")?;
            (JoinRelation::Before, self.parse_fact_ref()?)
        } else if self.peek_is_keyword("after") {
            self.expect_keyword("after")?;
            (JoinRelation::After, self.parse_fact_ref()?)
        } else if self.peek_is_keyword("same") {
            self.expect_keyword("same")?;
            self.expect_keyword("line")?;
            self.expect_keyword("as")?;
            (JoinRelation::SameLine, self.parse_fact_ref()?)
        } else if self.peek_is_keyword("adjacent") {
            self.expect_keyword("adjacent")?;
            self.expect_keyword("to")?;
            (JoinRelation::Adjacent, self.parse_fact_ref()?)
        } else {
            self.expect_keyword("matching")?;
            let target = self.parse_fact_ref()?;
            self.expect_keyword("on")?;
            let on = self.parse_key_pair_list()?;

            return Ok(CrossFactQueryAst {
                relation: JoinRelation::Matching,
                target,
                on,
            });
        };

        Ok(CrossFactQueryAst {
            relation,
            target,
            on: Vec::new(),
        })
    }

    fn starts_join_relation(&self) -> bool {
        if self.peek_is_keyword("matching") {
            return true;
        }

        if self.peek_is_keyword("same") && self.peek_at_is_keyword(1, "line") && self.peek_at_is_keyword(2, "as") {
            return true;
        }

        if self.peek_is_keyword("adjacent") && self.peek_at_is_keyword(1, "to") {
            return true;
        }

        let is_single_pos =
            self.peek_is_keyword("within") || self.peek_is_keyword("before") || self.peek_is_keyword("after");

        is_single_pos && self.peek_at_is_kind(1, DefTokenKind::Ident) && self.peek_at_is_kind(2, DefTokenKind::Dot)
    }

    fn parse_join_exemptions(&mut self) -> Result<Vec<JoinExemptionAst>, DefParseError> {
        let mut exemptions = Vec::new();

        while self.peek_is_keyword("unless") {
            self.expect_keyword("unless")?;

            if self.starts_join_relation() {
                let (relation, fact, on) = self.parse_join_relation()?;
                exemptions.push(JoinExemptionAst::Related { relation, fact, on });
            } else {
                exemptions.push(JoinExemptionAst::Condition(self.parse_expr_or()?));
            }
        }

        Ok(exemptions)
    }

    fn parse_fact_ref(&mut self) -> Result<FactRefAst, DefParseError> {
        let source_tok = self.expect_kind(DefTokenKind::Ident, "a source name")?;
        self.expect_kind(DefTokenKind::Dot, "'.'")?;
        let fact_tok = self.expect_kind(DefTokenKind::Ident, "a fact name")?;

        Ok(FactRefAst {
            source_name: source_tok.span.slice(self.source).to_string(),
            fact_name: fact_tok.span.slice(self.source).to_string(),
            span: source_tok.span.merge(fact_tok.span),
        })
    }

    fn parse_dotted_key_list(&mut self) -> Result<Vec<LiteralAst>, DefParseError> {
        self.expect_kind(DefTokenKind::OpenParen, "'('")?;
        let mut keys = vec![self.parse_dotted_key()?];

        while self.peek().is_some_and(|token| token.kind == DefTokenKind::Comma) {
            self.expect_kind(DefTokenKind::Comma, "','")?;
            keys.push(self.parse_dotted_key()?);
        }

        self.expect_kind(DefTokenKind::CloseParen, "')'")?;

        Ok(keys)
    }

    fn parse_dotted_key(&mut self) -> Result<LiteralAst, DefParseError> {
        let first = self.expect_kind(DefTokenKind::Ident, "a key field name")?;
        let mut value = first.span.slice(self.source).to_string();
        let mut span = first.span;

        while self.peek().is_some_and(|token| token.kind == DefTokenKind::Dot) {
            self.cursor += 1;
            let next = self.expect_kind(DefTokenKind::Ident, "a field name")?;
            value.push('.');
            value.push_str(next.span.slice(self.source));
            span = span.merge(next.span);
        }

        Ok(LiteralAst { value, span })
    }

    fn parse_rule(&mut self) -> Result<ParsedRule, DefParseError> {
        let severity = self.parse_severity()?;
        let id_token = self.expect_kind(DefTokenKind::Ident, "a rule identifier")?;

        if self.peek_is_keyword("for") {
            self.expect_keyword("for")?;
            self.expect_keyword("each")?;
            let var_tok = self.expect_kind(DefTokenKind::Ident, "a loop variable name")?;
            self.expect_keyword("in")?;
            let fact_tok = self.expect_kind(DefTokenKind::Ident, "a fact name")?;
            let filter = self.parse_optional_where()?;
            let excludes = self.parse_optional_excludes()?;
            let (message, why) = self.parse_message_and_why()?;
            let tags = self.parse_optional_tags()?;

            return Ok(ParsedRule::Fact(FactRuleAst {
                severity,
                id: id_token.span.slice(self.source).to_string(),
                id_span: id_token.span,
                var: var_tok.span.slice(self.source).to_string(),
                fact_name: fact_tok.span.slice(self.source).to_string(),
                fact_span: fact_tok.span,
                filter,
                excludes,
                message,
                why,
                tags,
            }));
        }

        if self.peek_is_keyword("unique") {
            self.expect_keyword("unique")?;
            let fact_tok = self.expect_kind(DefTokenKind::Ident, "a fact name")?;
            self.expect_keyword("by")?;
            let keys = self.parse_dotted_key_list()?;
            let excludes = self.parse_optional_excludes()?;
            let (message, why) = self.parse_message_and_why()?;
            let tags = self.parse_optional_tags()?;

            return Ok(ParsedRule::Unique(UniqueRuleAst {
                severity,
                id: id_token.span.slice(self.source).to_string(),
                id_span: id_token.span,
                fact_name: fact_tok.span.slice(self.source).to_string(),
                fact_span: fact_tok.span,
                keys,
                excludes,
                message,
                why,
                tags,
            }));
        }

        self.expect_keyword("forbid")?;
        let pattern = self.parse_forbid_pattern()?;
        let inner_match = self.parse_optional_inner_match()?;
        let filter = self.parse_optional_where()?;
        let excludes = self.parse_optional_excludes()?;
        let report = self.parse_optional_report()?;
        let (message, why) = self.parse_message_and_why()?;
        let tags = self.parse_optional_tags()?;

        Ok(ParsedRule::Pattern(RuleAst {
            severity,
            id: id_token.span.slice(self.source).to_string(),
            id_span: id_token.span,
            pattern,
            inner_match,
            filter,
            excludes,
            report,
            message,
            why,
            tags,
        }))
    }

    fn parse_optional_where(&mut self) -> Result<Option<ExprAst>, DefParseError> {
        if !self.peek_is_keyword("where") {
            return Ok(None);
        }

        self.expect_keyword("where")?;
        self.parse_expr_or().map(Some)
    }

    fn parse_optional_report(&mut self) -> Result<Option<LiteralAst>, DefParseError> {
        if !self.peek_is_keyword("report") {
            return Ok(None);
        }

        self.expect_keyword("report")?;
        let name = self.expect_kind(DefTokenKind::Ident, "a capture name")?;

        Ok(Some(LiteralAst {
            value: name.span.slice(self.source).to_string(),
            span: name.span,
        }))
    }

    fn parse_message_and_why(&mut self) -> Result<(LiteralAst, Option<LiteralAst>), DefParseError> {
        self.expect_keyword("message")?;
        let message = self.expect_literal("a message string")?;
        let why = if self.peek_is_keyword("why") {
            self.expect_keyword("why")?;
            Some(self.expect_literal("a why explanation string")?)
        } else {
            None
        };

        Ok((message, why))
    }

    fn parse_optional_tags(&mut self) -> Result<Vec<String>, DefParseError> {
        if !self.peek_is_keyword("tags") {
            return Ok(Vec::new());
        }

        self.expect_keyword("tags")?;
        let mut tags = Vec::new();

        loop {
            let literal = self.expect_literal("a tag string")?;
            if literal.value.is_empty() {
                return Err(DefParseError::new("tag name cannot be empty", literal.span));
            }
            if !tags.contains(&literal.value) {
                tags.push(literal.value);
            }
            if self.peek().is_some_and(|token| token.kind == DefTokenKind::Comma) {
                self.cursor += 1;
                continue;
            }
            break;
        }

        Ok(tags)
    }

    fn parse_expr_or(&mut self) -> Result<ExprAst, DefParseError> {
        let mut left = self.parse_expr_and()?;

        while self.peek().is_some_and(|token| token.kind == DefTokenKind::OrOr) {
            self.cursor += 1;
            let right = self.parse_expr_and()?;
            left = ExprAst::Or(Box::new(left), Box::new(right));
        }

        Ok(left)
    }

    fn parse_expr_and(&mut self) -> Result<ExprAst, DefParseError> {
        let mut left = self.parse_expr_cmp()?;

        while self.peek().is_some_and(|token| token.kind == DefTokenKind::AndAnd) {
            self.cursor += 1;
            let right = self.parse_expr_cmp()?;
            left = ExprAst::And(Box::new(left), Box::new(right));
        }

        Ok(left)
    }

    fn parse_expr_cmp(&mut self) -> Result<ExprAst, DefParseError> {
        let left = self.parse_expr_concat()?;

        if let ExprAst::Capture { ref name, span } = left
            && let Some(negated) = self.try_parse_contains_keyword()?
        {
            let pattern = if self.peek().is_some_and(|token| token.kind == DefTokenKind::String) {
                vec![PatternItemAst::Literal(self.expect_literal("a sub-pattern string")?)]
            } else {
                self.expect_kind(DefTokenKind::OpenParen, "'(' or a string literal")?;
                let sub = self.parse_pattern_alt()?;
                self.expect_kind(DefTokenKind::CloseParen, "')'")?;

                match sub {
                    PatternItemAst::Seq(items) => items,
                    other => vec![other],
                }
            };

            return Ok(ExprAst::Contains {
                target: name.clone(),
                target_span: span,
                pattern,
                negated,
            });
        }

        if let Some(negated) = self.try_parse_in_keyword()? {
            return self.parse_in_items(left, negated);
        }

        let op = match self.peek().map(|token| token.kind) {
            Some(DefTokenKind::EqEq) => CmpOp::Eq,
            Some(DefTokenKind::BangEq) => CmpOp::NotEq,
            Some(DefTokenKind::Lt) => CmpOp::Lt,
            Some(DefTokenKind::LtEq) => CmpOp::LtEq,
            Some(DefTokenKind::Gt) => CmpOp::Gt,
            Some(DefTokenKind::GtEq) => CmpOp::GtEq,
            _ => return Ok(left),
        };

        self.cursor += 1;
        let right = self.parse_expr_concat()?;

        Ok(ExprAst::Compare {
            op,
            left: Box::new(left),
            right: Box::new(right),
        })
    }

    fn parse_expr_concat(&mut self) -> Result<ExprAst, DefParseError> {
        let mut left = self.parse_expr_unary()?;

        while let Some(token) = self.peek().copied() {
            match token.kind {
                DefTokenKind::Plus => {
                    self.cursor += 1;
                    let right = self.parse_expr_unary()?;
                    left = ExprAst::Concat(Box::new(left), Box::new(right));
                }
                DefTokenKind::Minus => {
                    self.cursor += 1;
                    let right = self.parse_expr_unary()?;
                    left = ExprAst::Sub(Box::new(left), Box::new(right));
                }
                // The lexer attaches '-' to immediately following digits, so `a -1` and `a-1`
                // arrive as `[Ident("a"), Number("-1")]` rather than `[Ident, Minus, Number]`.
                DefTokenKind::Number if token.span.slice(self.source).starts_with('-') => {
                    let raw = token.span.slice(self.source);
                    let magnitude = raw[1..]
                        .parse::<i64>()
                        .map_err(|_| DefParseError::new(format!("invalid integer literal '{raw}'"), token.span))?;
                    self.cursor += 1;
                    left = ExprAst::Sub(Box::new(left), Box::new(ExprAst::Int(magnitude)));
                }
                _ => break,
            }
        }

        Ok(left)
    }

    fn try_parse_in_keyword(&mut self) -> Result<Option<bool>, DefParseError> {
        if self.peek_is_keyword("in") {
            self.cursor += 1;

            return Ok(Some(false));
        }

        if self.peek_is_keyword("not") {
            self.expect_keyword("not")?;
            self.expect_keyword("in")?;

            return Ok(Some(true));
        }

        Ok(None)
    }

    fn parse_in_items(&mut self, value: ExprAst, negated: bool) -> Result<ExprAst, DefParseError> {
        self.expect_kind(DefTokenKind::OpenParen, "'('")?;
        let mut items = vec![self.parse_expr_concat()?];

        while self.peek().is_some_and(|token| token.kind == DefTokenKind::Comma) {
            self.cursor += 1;
            items.push(self.parse_expr_concat()?);
        }

        self.expect_kind(DefTokenKind::CloseParen, "')'")?;

        Ok(ExprAst::In {
            value: Box::new(value),
            items,
            negated,
        })
    }

    fn try_parse_contains_keyword(&mut self) -> Result<Option<bool>, DefParseError> {
        if self.peek_is_keyword("contains") {
            self.cursor += 1;

            return Ok(Some(false));
        }

        if self.peek_is_keyword("does") {
            self.expect_keyword("does")?;
            self.expect_keyword("not")?;
            self.expect_keyword("contain")?;

            return Ok(Some(true));
        }

        Ok(None)
    }

    fn parse_expr_unary(&mut self) -> Result<ExprAst, DefParseError> {
        if self.peek().is_some_and(|token| token.kind == DefTokenKind::Bang) {
            self.cursor += 1;

            return Ok(ExprAst::Not(Box::new(self.parse_expr_unary()?)));
        }

        self.parse_expr_postfix()
    }

    fn parse_expr_postfix(&mut self) -> Result<ExprAst, DefParseError> {
        let mut expr = self.parse_expr_primary()?;

        while self.peek().is_some_and(|token| token.kind == DefTokenKind::Dot) {
            self.cursor += 1;
            let method_tok = self.expect_kind(DefTokenKind::Ident, "a method name")?;
            let method_name = method_tok.span.slice(self.source);
            let Some((method, arity)) = StringMethod::from_name(method_name) else {
                return Err(DefParseError::new(
                    format!("unknown string helper '.{method_name}()'"),
                    method_tok.span,
                ));
            };

            self.expect_kind(DefTokenKind::OpenParen, "'('")?;
            let mut args = Vec::new();
            for index in 0..arity {
                if index > 0 {
                    self.expect_kind(DefTokenKind::Comma, "','")?;
                }
                args.push(self.parse_expr_or()?);
            }
            self.expect_kind(DefTokenKind::CloseParen, "')'")?;

            expr = ExprAst::Call {
                receiver: Box::new(expr),
                method,
                args,
                span: method_tok.span,
            };
        }

        Ok(expr)
    }

    fn parse_expr_primary(&mut self) -> Result<ExprAst, DefParseError> {
        let Some(token) = self.peek().copied() else {
            return Err(DefParseError::new(
                "expected an expression, found end of input",
                self.eof_span(),
            ));
        };

        match token.kind {
            DefTokenKind::OpenParen => {
                self.cursor += 1;
                let inner = self.parse_expr_or()?;
                self.expect_kind(DefTokenKind::CloseParen, "')'")?;

                Ok(inner)
            }
            DefTokenKind::String => {
                let lit = self.expect_literal("a string literal")?;

                Ok(ExprAst::String(lit.value))
            }
            DefTokenKind::Number => {
                self.cursor += 1;
                let raw = token.span.slice(self.source);
                let num = raw
                    .parse::<i64>()
                    .map_err(|_| DefParseError::new(format!("invalid integer '{raw}'"), token.span))?;

                Ok(ExprAst::Int(num))
            }
            DefTokenKind::Ident => {
                self.cursor += 1;
                let text = token.span.slice(self.source);

                match text {
                    "true" => Ok(ExprAst::Bool(true)),
                    "false" => Ok(ExprAst::Bool(false)),
                    "count" if self.peek().is_some_and(|tok| tok.kind == DefTokenKind::OpenParen) => {
                        self.parse_count_expr(token.span)
                    }
                    "sum" if self.peek().is_some_and(|tok| tok.kind == DefTokenKind::OpenParen) => {
                        self.parse_sum_expr(token.span)
                    }
                    "exists" if self.starts_join_relation() => Ok(ExprAst::ExistsFact {
                        query: self.parse_cross_fact_query()?,
                    }),
                    "lookup" if self.peek().is_some_and(|tok| tok.kind == DefTokenKind::OpenParen) => {
                        self.parse_lookup_fact_expr()
                    }
                    "format" if self.peek().is_some_and(|tok| tok.kind == DefTokenKind::OpenParen) => {
                        self.parse_format_expr()
                    }
                    "resolve" if self.peek().is_some_and(|tok| tok.kind == DefTokenKind::OpenParen) => {
                        self.parse_resolve_expr()
                    }
                    "all" | "any" | "none"
                        if self.peek_at_is_kind(0, DefTokenKind::Ident) && self.peek_at_is_keyword(1, "in") =>
                    {
                        let kind = match text {
                            "all" => QuantifierKind::All,
                            "any" => QuantifierKind::Any,
                            _ => QuantifierKind::None,
                        };
                        self.parse_quantify_expr(kind)
                    }
                    "item" if self.peek().is_some_and(|tok| tok.kind == DefTokenKind::OpenParen) => {
                        self.parse_item_expr()
                    }
                    "item_count" if self.peek().is_some_and(|tok| tok.kind == DefTokenKind::OpenParen) => {
                        self.parse_item_count_expr()
                    }
                    _ => {
                        if self.peek().is_some_and(|tok| tok.kind == DefTokenKind::OpenParen) {
                            self.parse_define_call(text.to_string(), token.span)
                        } else {
                            let (name, span) = self.read_dotted_field_suffix(text.to_string(), token.span);

                            Ok(ExprAst::Capture { name, span })
                        }
                    }
                }
            }
            _ => Err(DefParseError::new(
                format!("expected an expression, found '{}'", token.span.slice(self.source)),
                token.span,
            )),
        }
    }

    fn read_dotted_field_suffix(&mut self, mut name: String, mut span: Span) -> (String, Span) {
        // Consume dotted field paths (e.g. `r.has_tag`, `r.file.dir`) while leaving
        // `.method(...)` calls for `parse_expr_postfix`.
        while self.peek().is_some_and(|tok| tok.kind == DefTokenKind::Dot)
            && self
                .tokens
                .get(self.cursor + 1)
                .is_some_and(|tok| tok.kind == DefTokenKind::Ident)
            && !self
                .tokens
                .get(self.cursor + 2)
                .is_some_and(|tok| tok.kind == DefTokenKind::OpenParen)
        {
            self.cursor += 1;
            let field_tok = self.tokens[self.cursor];
            self.cursor += 1;
            name.push('.');
            name.push_str(field_tok.span.slice(self.source));
            span = Span::new(span.start, field_tok.span.end);
        }

        (name, span)
    }

    fn parse_count_expr(&mut self, span: Span) -> Result<ExprAst, DefParseError> {
        self.expect_kind(DefTokenKind::OpenParen, "'('")?;

        if self.peek().is_some_and(|tok| tok.kind == DefTokenKind::CloseParen) {
            self.cursor += 1;

            return Ok(ExprAst::GroupCount { fact: None, span });
        }

        if self.starts_join_relation() {
            let query = self.parse_cross_fact_query()?;
            self.expect_kind(DefTokenKind::CloseParen, "')'")?;

            return Ok(ExprAst::CountFact { query });
        }

        if self.peek_at_is_kind(0, DefTokenKind::Ident)
            && self.peek_at_is_kind(1, DefTokenKind::Dot)
            && self.peek_at_is_kind(2, DefTokenKind::Ident)
            && self.peek_at_is_kind(3, DefTokenKind::CloseParen)
        {
            let fact = self.parse_fact_ref()?;
            self.expect_kind(DefTokenKind::CloseParen, "')'")?;

            return Ok(ExprAst::GroupCount { fact: Some(fact), span });
        }

        let target_tok = self.expect_kind(DefTokenKind::Ident, "a capture or field name")?;
        let target = self
            .read_dotted_field_suffix(target_tok.span.slice(self.source).to_string(), target_tok.span)
            .0;
        self.expect_kind(DefTokenKind::Comma, "','")?;
        let sub = self.parse_pattern_alt()?;
        self.expect_kind(DefTokenKind::CloseParen, "')'")?;

        let pattern = match sub {
            PatternItemAst::Seq(items) => items,
            other => vec![other],
        };

        Ok(ExprAst::Count {
            target,
            target_span: target_tok.span,
            pattern,
        })
    }

    fn parse_sum_expr(&mut self, span: Span) -> Result<ExprAst, DefParseError> {
        self.expect_kind(DefTokenKind::OpenParen, "'('")?;

        if self.starts_join_relation() {
            let query = self.parse_cross_fact_query()?;
            self.expect_kind(DefTokenKind::Comma, "','")?;
            let field = self.parse_dotted_key()?;
            self.expect_kind(DefTokenKind::CloseParen, "')'")?;

            return Ok(ExprAst::SumFact { query, field });
        }

        let field = self.parse_dotted_key()?;
        self.expect_kind(DefTokenKind::CloseParen, "')'")?;

        Ok(ExprAst::GroupSum { field, span })
    }

    fn parse_lookup_fact_expr(&mut self) -> Result<ExprAst, DefParseError> {
        self.expect_kind(DefTokenKind::OpenParen, "'('")?;
        let query = self.parse_cross_fact_query()?;
        self.expect_kind(DefTokenKind::Comma, "','")?;
        let field = self.parse_dotted_key()?;
        self.expect_kind(DefTokenKind::CloseParen, "')'")?;

        Ok(ExprAst::LookupFact { query, field })
    }

    fn parse_format_expr(&mut self) -> Result<ExprAst, DefParseError> {
        self.expect_kind(DefTokenKind::OpenParen, "'('")?;
        let template = self.expect_literal("a format template string")?;
        self.expect_kind(DefTokenKind::CloseParen, "')'")?;

        Ok(ExprAst::Format { template })
    }

    fn parse_resolve_expr(&mut self) -> Result<ExprAst, DefParseError> {
        self.expect_kind(DefTokenKind::OpenParen, "'('")?;
        let text = Box::new(self.parse_expr_or()?);
        self.expect_kind(DefTokenKind::Comma, "','")?;
        self.expect_keyword("matching")?;
        let target = self.parse_fact_ref()?;
        self.expect_keyword("on")?;
        self.expect_kind(DefTokenKind::OpenParen, "'('")?;
        let key = self.parse_dotted_key()?;
        self.expect_kind(DefTokenKind::CloseParen, "')'")?;
        self.expect_kind(DefTokenKind::Comma, "','")?;
        let value = self.parse_dotted_key()?;

        let (open, close) = if self.peek().is_some_and(|tok| tok.kind == DefTokenKind::Comma) {
            self.cursor += 1;
            let open = self.expect_literal("an opening delimiter string")?;
            self.expect_kind(DefTokenKind::Comma, "','")?;
            let close = self.expect_literal("a closing delimiter string")?;
            (Some(open), Some(close))
        } else {
            (None, None)
        };

        self.expect_kind(DefTokenKind::CloseParen, "')'")?;

        Ok(ExprAst::Resolve {
            text,
            target,
            key,
            value,
            open,
            close,
        })
    }

    fn parse_quantify_expr(&mut self, kind: QuantifierKind) -> Result<ExprAst, DefParseError> {
        let var_tok = self.expect_kind(DefTokenKind::Ident, "a loop variable name")?;
        self.expect_keyword("in")?;
        let target_tok = self.expect_kind(DefTokenKind::Ident, "a capture or field name")?;
        let target = self
            .read_dotted_field_suffix(target_tok.span.slice(self.source).to_string(), target_tok.span)
            .0;
        self.expect_keyword("by")?;
        let sep = self.expect_literal("a separator string")?;
        self.expect_kind(DefTokenKind::OpenParen, "'('")?;
        let predicate = self.parse_expr_or()?;
        self.expect_kind(DefTokenKind::CloseParen, "')'")?;

        Ok(ExprAst::Quantify {
            kind,
            var: var_tok.span.slice(self.source).to_string(),
            target,
            target_span: target_tok.span,
            separator: sep.value,
            separator_span: sep.span,
            predicate: Box::new(predicate),
        })
    }

    fn parse_item_expr(&mut self) -> Result<ExprAst, DefParseError> {
        self.expect_kind(DefTokenKind::OpenParen, "'('")?;
        let target_tok = self.expect_kind(DefTokenKind::Ident, "a capture or field name")?;
        let target = self
            .read_dotted_field_suffix(target_tok.span.slice(self.source).to_string(), target_tok.span)
            .0;
        self.expect_kind(DefTokenKind::Comma, "','")?;
        let sep = self.expect_literal("a separator string")?;
        self.expect_kind(DefTokenKind::Comma, "','")?;
        let index = self.parse_expr_or()?;
        self.expect_kind(DefTokenKind::CloseParen, "')'")?;

        Ok(ExprAst::Item {
            target,
            target_span: target_tok.span,
            separator: sep.value,
            separator_span: sep.span,
            index: Box::new(index),
        })
    }

    fn parse_item_count_expr(&mut self) -> Result<ExprAst, DefParseError> {
        self.expect_kind(DefTokenKind::OpenParen, "'('")?;
        let target_tok = self.expect_kind(DefTokenKind::Ident, "a capture or field name")?;
        let target = self
            .read_dotted_field_suffix(target_tok.span.slice(self.source).to_string(), target_tok.span)
            .0;
        self.expect_kind(DefTokenKind::Comma, "','")?;
        let sep = self.expect_literal("a separator string")?;
        self.expect_kind(DefTokenKind::CloseParen, "')'")?;

        Ok(ExprAst::ItemCount {
            target,
            target_span: target_tok.span,
            separator: sep.value,
            separator_span: sep.span,
        })
    }

    fn parse_define_call(&mut self, name: String, span: Span) -> Result<ExprAst, DefParseError> {
        self.expect_kind(DefTokenKind::OpenParen, "'('")?;
        let mut args = Vec::new();

        if !self.peek().is_some_and(|tok| tok.kind == DefTokenKind::CloseParen) {
            loop {
                args.push(self.parse_expr_or()?);
                if !self.peek().is_some_and(|tok| tok.kind == DefTokenKind::Comma) {
                    break;
                }
                self.cursor += 1;
            }
        }

        self.expect_kind(DefTokenKind::CloseParen, "')'")?;

        Ok(ExprAst::CallDefine { name, span, args })
    }

    fn parse_optional_excludes(&mut self) -> Result<Vec<String>, DefParseError> {
        if !self.peek_is_keyword("excluding") {
            return Ok(Vec::new());
        }

        self.expect_keyword("excluding")?;
        self.parse_string_list("an exclude glob string")
    }

    fn parse_forbid_pattern(&mut self) -> Result<Vec<PatternItemAst>, DefParseError> {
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

    fn parse_pattern_alt(&mut self) -> Result<PatternItemAst, DefParseError> {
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

    fn parse_pattern_seq(&mut self) -> Result<Vec<PatternItemAst>, DefParseError> {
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

    fn try_parse_pattern_rep(&mut self) -> Result<Option<PatternItemAst>, DefParseError> {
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

    fn try_parse_pattern_item(&mut self) -> Result<Option<PatternItemAst>, DefParseError> {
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
            if let Some(assertion) = self.try_parse_assertion(token)? {
                return Ok(Some(assertion));
            }

            let text = token.span.slice(self.source);

            if matches!(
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
            ) {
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

            let item = match text {
                "ident" => PatternItemAst::Builtin {
                    kind: BuiltinToken::Ident,
                    span: token.span,
                },
                "int" => PatternItemAst::Builtin {
                    kind: BuiltinToken::Int,
                    span: token.span,
                },
                "str" => PatternItemAst::Builtin {
                    kind: BuiltinToken::Str,
                    span: token.span,
                },
                "newline" => PatternItemAst::Builtin {
                    kind: BuiltinToken::Newline,
                    span: token.span,
                },
                "parens" => PatternItemAst::Builtin {
                    kind: BuiltinToken::Parens,
                    span: token.span,
                },
                "braces" => PatternItemAst::Builtin {
                    kind: BuiltinToken::Braces,
                    span: token.span,
                },
                "brackets" => PatternItemAst::Builtin {
                    kind: BuiltinToken::Brackets,
                    span: token.span,
                },
                _ => PatternItemAst::Named {
                    name: text.to_string(),
                    span: token.span,
                },
            };

            return Ok(Some(item));
        }

        Ok(None)
    }

    /// Parses `[not] followed by <item>` and `[not] preceded by <item>` pattern assertions.
    fn try_parse_assertion(&mut self, token: DefToken) -> Result<Option<PatternItemAst>, DefParseError> {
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

    fn parse_test(&mut self) -> Result<ParsedTest, DefParseError> {
        self.expect_keyword("test")?;
        let name = self.expect_string("a test name string")?;

        if self.peek().is_some_and(|token| token.kind == DefTokenKind::OpenBrace) {
            return Ok(ParsedTest::Multi(self.parse_multi_test(name.value)?));
        }

        self.expect_keyword("on")?;
        let source_token = self.expect_kind(DefTokenKind::Ident, "a source name")?;
        let triple = self.expect_kind(DefTokenKind::TripleString, "a triple-quoted snippet")?;
        let input = dedent_triple_string(triple.span.slice(self.source));
        let expect = self.parse_expect()?;

        Ok(ParsedTest::Single(TestAst {
            name: name.value,
            source_name: source_token.span.slice(self.source).to_string(),
            source_span: source_token.span,
            input,
            expect,
        }))
    }

    fn parse_multi_test(&mut self, name: String) -> Result<MultiTestAst, DefParseError> {
        self.expect_kind(DefTokenKind::OpenBrace, "'{'")?;
        let mut files = Vec::new();

        while self.peek_is_keyword("file") {
            self.expect_keyword("file")?;
            let path = self.expect_string("a test file path")?;
            self.expect_kind(DefTokenKind::Equals, "'='")?;
            let triple = self.expect_kind(DefTokenKind::TripleString, "a triple-quoted snippet")?;
            let input = dedent_triple_string(triple.span.slice(self.source));
            self.consume_optional_semicolon();

            files.push(TestFileAst {
                path: path.value,
                path_span: path.span,
                input,
            });
        }

        if files.is_empty() {
            return Err(DefParseError::new(
                "expected at least one 'file' entry in multi-file test block",
                self.peek().map_or_else(|| self.eof_span(), |token| token.span),
            ));
        }

        let expect = self.parse_expect()?;
        self.consume_optional_semicolon();
        self.expect_kind(DefTokenKind::CloseBrace, "'}'")?;

        Ok(MultiTestAst { name, files, expect })
    }

    fn consume_optional_semicolon(&mut self) {
        if self.peek().is_some_and(|token| token.kind == DefTokenKind::Semicolon) {
            self.cursor += 1;
        }
    }

    fn parse_expect(&mut self) -> Result<TestExpectAst, DefParseError> {
        self.expect_keyword("expect")?;
        let target = self.expect_kind(DefTokenKind::Ident, "'none' or a rule identifier")?;
        let target_text = target.span.slice(self.source);

        if target_text == "none" {
            return Ok(TestExpectAst::None);
        }

        if !self.peek_is_keyword("at") {
            return Ok(TestExpectAst::Rule {
                rule_id: target_text.to_string(),
                rule_span: target.span,
            });
        }

        self.expect_keyword("at")?;
        let line_token = self.expect_kind(DefTokenKind::Number, "a 1-based line number")?;
        let line_text = line_token.span.slice(self.source);
        let line = line_text
            .parse::<u32>()
            .map_err(|_| DefParseError::new(format!("invalid line number '{line_text}'"), line_token.span))?;

        if line == 0 {
            return Err(DefParseError::new("line numbers must be >= 1", line_token.span));
        }

        Ok(TestExpectAst::RuleAt {
            rule_id: target_text.to_string(),
            rule_span: target.span,
            line,
            line_span: line_token.span,
        })
    }

    fn peek_is_keyword(&self, expected: &str) -> bool {
        self.peek_at_is_keyword(0, expected)
    }

    fn peek_at_is_keyword(&self, offset: usize, expected: &str) -> bool {
        self.tokens
            .get(self.cursor + offset)
            .is_some_and(|token| token.kind == DefTokenKind::Ident && token.span.slice(self.source) == expected)
    }

    fn peek_at_is_kind(&self, offset: usize, kind: DefTokenKind) -> bool {
        self.tokens
            .get(self.cursor + offset)
            .is_some_and(|token| token.kind == kind)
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

fn collapse_seq(mut items: Vec<PatternItemAst>) -> PatternItemAst {
    if items.len() == 1 {
        items.pop().expect("len == 1")
    } else {
        PatternItemAst::Seq(items)
    }
}

fn unescape_char(raw: &str, span: Span) -> Result<char, DefParseError> {
    let unescaped = unescape_string(raw);
    let mut chars = unescaped.chars();

    match (chars.next(), chars.next()) {
        (Some(ch), None) => Ok(ch),
        _ => Err(DefParseError::new(
            format!("character literal {raw} must contain exactly one character"),
            span,
        )),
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
    fn parse_definition_valid_source_sets_includes() {
        // Arrange.
        let source = SAMPLE;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        assert_eq!(ast.includes, vec!["**/*.txt"]);
    }

    #[test]
    fn parse_definition_multiple_from_globs_sets_all_includes() {
        // Arrange.
        let source = r#"source notes from "**/*.txt", "**/*.md" {}"#;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        assert_eq!(ast.includes, vec!["**/*.txt", "**/*.md"]);
    }

    #[test]
    fn parse_definition_excluding_clause_sets_excludes() {
        // Arrange.
        let source = r#"source notes from "**/*.txt" excluding "**/gen/**", "**/tmp/**" {}"#;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        assert_eq!(ast.excludes, vec!["**/gen/**", "**/tmp/**"]);
    }

    #[test]
    fn parse_definition_ignore_comments_parses_line_and_block_specs() {
        // Arrange.
        let source = r##"source cs from "**/*.cs" { ignore comments "//", "#", "/*".."*/" }"##;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        assert_eq!(ast.comments.len(), 3);
    }

    #[test]
    fn parse_definition_ignore_comments_block_marker_preserves_delimiters() {
        // Arrange.
        let source = r#"source cs from "**/*.cs" { ignore comments "/*".."*/" }"#;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        assert!(matches!(
            &ast.comments[0],
            crate::CommentSpecAst::Block { start, end } if start.value == "/*" && end.value == "*/"
        ));
    }

    #[test]
    fn parse_definition_ignore_strings_parses_single_and_paired_delimiters() {
        // Arrange.
        let source = r#"source cs from "**/*.cs" { ignore strings "\"", "@\"".."\"", "`" }"#;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        assert_eq!(ast.strings.len(), 3);
    }

    #[test]
    fn parse_definition_ignore_strings_paired_delimiter_preserves_end() {
        // Arrange.
        let source = r#"source cs from "**/*.cs" { ignore strings "@\"".."\"" }"#;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        assert_eq!(
            (
                ast.strings[0].start.value.as_str(),
                ast.strings[0].end.as_ref().map(|lit| lit.value.as_str())
            ),
            ("@\"", Some("\""))
        );
    }

    #[test]
    fn parse_definition_ignore_strings_except_parses_interpolation() {
        // Arrange.
        let source = r#"source cs from "**/*.cs" { ignore strings "\"" except "$\"".."{" }"#;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        assert_eq!(
            (
                ast.interpolations[0].prefix.value.as_str(),
                ast.interpolations[0].expr_open.value.as_str()
            ),
            ("$\"", "{")
        );
    }

    #[test]
    fn parse_definition_ignore_unknown_kind_returns_error() {
        // Arrange.
        let source = r#"source cs from "**/*.cs" { ignore whitespace " " }"#;

        // Act.
        let err = parse_definition(source).unwrap_err();

        // Assert.
        assert_eq!(err.message, "expected 'comments' or 'strings', found 'whitespace'");
    }

    #[test]
    fn parse_definition_trailing_comma_in_from_returns_error() {
        // Arrange.
        let source = r#"source notes from "**/*.txt", {}"#;

        // Act.
        let err = parse_definition(source).unwrap_err();

        // Assert.
        assert_eq!(err.message, "expected a file glob string, found '{'");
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
        assert!(matches!(
            &ast.rules[0].pattern[0],
            crate::PatternItemAst::Literal(lit) if lit.value == "TODO"
        ));
    }

    #[test]
    fn parse_definition_sequence_forbid_parses_all_literals() {
        // Arrange.
        let source = r#"source js from "*.js" { warn NO_LOG forbid "console" "." "log" message "Avoid console.log." }"#;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        let values: Vec<&str> = ast.rules[0]
            .pattern
            .iter()
            .filter_map(|item| match item {
                crate::PatternItemAst::Literal(lit) => Some(lit.value.as_str()),
                _ => None,
            })
            .collect();

        assert_eq!(values, vec!["console", ".", "log"]);
    }

    #[test]
    fn parse_definition_builtin_tokens_parse_all_classes() {
        // Arrange.
        let source = r#"source x from "*.x" { warn R forbid ident int str newline message "m" }"#;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        let kinds: Vec<crate::BuiltinToken> = ast.rules[0]
            .pattern
            .iter()
            .filter_map(|item| match item {
                crate::PatternItemAst::Builtin { kind, .. } => Some(*kind),
                _ => None,
            })
            .collect();

        assert_eq!(
            kinds,
            vec![
                crate::BuiltinToken::Ident,
                crate::BuiltinToken::Int,
                crate::BuiltinToken::Str,
                crate::BuiltinToken::Newline,
            ]
        );
    }

    #[test]
    fn parse_definition_rule_excluding_sets_rule_excludes() {
        // Arrange.
        let source =
            r#"source txt from "**/*.txt" { warn NO_TODO forbid "TODO" excluding "**/gen/**", "*.tmp" message "m" }"#;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        assert_eq!(ast.rules[0].excludes, vec!["**/gen/**", "*.tmp"]);
    }

    #[test]
    fn parse_definition_where_precedence_binds_and_tighter_than_or() {
        // Arrange.
        let source = r#"source x from "*.x" { warn R forbid a:int where a == 1 || a > 2 && a <= 5 message "m" }"#;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        assert!(matches!(
            &ast.rules[0].filter,
            Some(crate::ExprAst::Or(_, rhs)) if matches!(rhs.as_ref(), crate::ExprAst::And(_, _))
        ));
    }

    #[test]
    fn parse_definition_why_clause_parses_optional_explanation() {
        // Arrange.
        let source =
            r#"source x from "*.x" { warn R forbid target:ident message "Bad '{target}'." why "Avoid '{target}'." }"#;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        assert_eq!(
            ast.rules[0].why.as_ref().map(|lit| lit.value.as_str()),
            Some("Avoid '{target}'.")
        );
    }

    #[test]
    fn parse_definition_named_capture_parses_capture_node() {
        // Arrange.
        let source = r#"source x from "*.x" { warn R forbid target:ident message "m" }"#;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        assert!(matches!(
            &ast.rules[0].pattern[0],
            crate::PatternItemAst::Capture { name, .. } if name == "target"
        ));
    }

    #[test]
    fn parse_definition_pattern_declaration_parses_name_and_body() {
        // Arrange.
        let source = r#"source x from "*.x" { pattern qual = ident ("." ident)* warn R forbid qual message "m" }"#;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        assert_eq!(ast.pattern_decls[0].name, "qual");
    }

    #[test]
    fn parse_definition_alternation_and_quantifiers_parse_combinators() {
        // Arrange.
        let source = r#"source x from "*.x" { warn R forbid ("A" | "B") "c"? "d"* "e"+ message "m" }"#;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        let pattern = &ast.rules[0].pattern;

        assert!(
            matches!(&pattern[0], crate::PatternItemAst::Alt(_))
                && matches!(&pattern[1], crate::PatternItemAst::Optional(_))
                && matches!(&pattern[2], crate::PatternItemAst::ZeroOrMore(_))
                && matches!(&pattern[3], crate::PatternItemAst::OneOrMore(_))
        );
    }

    #[test]
    fn parse_definition_ellipsis_parses_skip_item() {
        // Arrange.
        let source = r#"source x from "*.x" { warn R forbid "(" ... ")" message "m" }"#;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        assert!(matches!(
            ast.rules[0].pattern[1],
            crate::PatternItemAst::Ellipsis { .. }
        ));
    }

    #[test]
    fn parse_definition_paired_delimiter_tokens_parse_all_kinds() {
        // Arrange.
        let source = r#"source x from "*.x" { warn R forbid parens braces brackets message "m" }"#;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        let kinds: Vec<crate::BuiltinToken> = ast.rules[0]
            .pattern
            .iter()
            .filter_map(|item| match item {
                crate::PatternItemAst::Builtin { kind, .. } => Some(*kind),
                _ => None,
            })
            .collect();

        assert_eq!(
            kinds,
            vec![
                crate::BuiltinToken::Parens,
                crate::BuiltinToken::Braces,
                crate::BuiltinToken::Brackets,
            ]
        );
    }

    #[test]
    fn parse_definition_custom_token_parses_ranges_negation_and_quantifiers() {
        // Arrange.
        let source = r#"source x from "*.x" { token hex = ('0'..'9' | 'a'..'f')+ token rest = (~'\n')* }"#;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        assert_eq!(ast.token_decls.len(), 2);
    }

    #[test]
    fn parse_definition_valid_rule_unescapes_message() {
        // Arrange.
        let source = r#"source txt from "*.txt" { error R forbid "x" message "Say \"hi\"" }"#;

        // Act.
        let ast = parse_definition(source).unwrap();

        // Assert.
        assert_eq!(ast.rules[0].message.value, "Say \"hi\"");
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
    fn parse_definition_empty_in_list_reports_exact_span() {
        // Arrange.
        let source = r#"source x from "*.x" { warn R forbid p:ident where p in () message "m" }"#;

        // Act.
        let err = parse_definition(source).unwrap_err();

        // Assert.
        assert_eq!(err.span, Span::new(56, 57));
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

    #[test]
    fn parse_definition_file_rule_expectation_sets_name_and_source() {
        // Arrange.
        let source = r#"
source txt from "**/*.txt" {
  warn NO_TODO forbid "TODO" message "Remove TODO."
}

test "Flags TODO" on txt """
  ok
  TODO
""" expect NO_TODO at 2
"#;

        // Act.
        let file = super::parse_definition_file(source).unwrap();

        // Assert.
        assert_eq!(
            (file.tests[0].name.as_str(), file.tests[0].source_name.as_str()),
            ("Flags TODO", "txt")
        );
    }

    #[test]
    fn parse_definition_file_dedents_triple_quoted_input() {
        // Arrange.
        let source = r#"
source txt from "**/*.txt" {
  warn NO_TODO forbid "TODO" message "Remove TODO."
}

test "Flags TODO" on txt """
  ok
    TODO
""" expect NO_TODO at 2
"#;

        // Act.
        let file = super::parse_definition_file(source).unwrap();

        // Assert.
        assert_eq!(file.tests[0].input, "ok\n  TODO");
    }

    #[test]
    fn parse_definition_file_expect_rule_at_parses_rule_and_line() {
        // Arrange.
        let source = r#"
source txt from "**/*.txt" {
  warn NO_TODO forbid "TODO" message "Remove TODO."
}

test "Flags TODO" on txt """
  TODO
""" expect NO_TODO at 1
"#;

        // Act.
        let file = super::parse_definition_file(source).unwrap();

        // Assert.
        assert!(matches!(
            &file.tests[0].expect,
            crate::TestExpectAst::RuleAt { rule_id, line: 1, .. } if rule_id == "NO_TODO"
        ));
    }

    #[test]
    fn parse_definition_file_expect_none_parses_none_variant() {
        // Arrange.
        let source = r#"
source txt from "**/*.txt" {
  warn NO_TODO forbid "TODO" message "Remove TODO."
}

test "Allows clean input" on txt """
  all good
""" expect none
"#;

        // Act.
        let file = super::parse_definition_file(source).unwrap();

        // Assert.
        assert_eq!(file.tests[0].expect, crate::TestExpectAst::None);
    }

    #[test]
    fn parse_definition_file_zero_line_number_returns_error() {
        // Arrange.
        let source = r#"
source txt from "*.txt" {}
test "Bad line" on txt """
  x
""" expect R at 0
"#;

        // Act.
        let err = super::parse_definition_file(source).unwrap_err();

        // Assert.
        assert_eq!(err.message, "line numbers must be >= 1");
    }

    #[test]
    fn parse_definition_file_multi_file_test_parses_files_and_expect() {
        // Arrange.
        let source = r#"
source a from "*.a" {}
source b from "*.b" {}

test "Cross-file" {
  file "one.a" = """
    hello
  """;
  file "two.b" = """
    world
  """;
  expect MISSING at 1
}
"#;

        // Act.
        let file = super::parse_definition_file(source).unwrap();

        // Assert.
        assert_eq!(file.multi_tests.len(), 1);
        assert_eq!(file.multi_tests[0].name, "Cross-file");
        assert_eq!(file.multi_tests[0].files.len(), 2);
        assert_eq!(file.multi_tests[0].files[0].path, "one.a");
        assert_eq!(file.multi_tests[0].files[0].input, "hello");
        assert_eq!(file.multi_tests[0].files[1].path, "two.b");
        assert!(matches!(
            &file.multi_tests[0].expect,
            crate::TestExpectAst::RuleAt { rule_id, line: 1, .. } if rule_id == "MISSING"
        ));
    }

    #[test]
    fn parse_definition_unique_with_dotted_key_parses_metadata_field() {
        // Arrange.
        let source = r#"
source policy from "**/*.policy" {
  fact Rule match "rule" name:ident
  error DUP_RULE
    unique Rule by (file.dir, name)
    message "Duplicate '{name}' in '{file.dir}'."
}
"#;

        // Act.
        let parsed = parse_definition(source).unwrap();
        let keys: Vec<&str> = parsed.unique_rules[0].keys.iter().map(|k| k.value.as_str()).collect();

        // Assert.
        assert_eq!(keys, vec!["file.dir", "name"]);
    }

    #[test]
    fn parse_definition_file_multi_file_test_without_files_returns_error() {
        // Arrange.
        let source = r#"
source a from "*.a" {}
test "Empty" {
  expect none
}
"#;

        // Act.
        let err = super::parse_definition_file(source).unwrap_err();

        // Assert.
        assert_eq!(
            err.message,
            "expected at least one 'file' entry in multi-file test block"
        );
    }

    #[test]
    fn parse_definition_lookahead_and_lookbehind_parse_assertions() {
        // Arrange.
        let source = r#"
source s from "*.s" {
  warn R
    forbid not preceded by "unsafe" "allow" not followed by ("if" | "else")
    message "m"
}
"#;

        // Act.
        let parsed = parse_definition(source).unwrap();
        let pattern = &parsed.rules[0].pattern;

        // Assert.
        assert!(
            matches!(pattern[0], crate::PatternItemAst::Lookbehind { negated: true, .. })
                && matches!(pattern[1], crate::PatternItemAst::Literal(_))
                && matches!(pattern[2], crate::PatternItemAst::Lookahead { negated: true, .. })
        );
    }

    #[test]
    fn parse_definition_positive_lookahead_and_lookbehind_parse_unnegated() {
        // Arrange.
        let source = r#"
source s from "*.s" {
  warn R
    forbid preceded by "pub" "fn" followed by ident
    message "m"
}
"#;

        // Act.
        let parsed = parse_definition(source).unwrap();
        let pattern = &parsed.rules[0].pattern;

        // Assert.
        assert!(
            matches!(pattern[0], crate::PatternItemAst::Lookbehind { negated: false, .. })
                && matches!(pattern[2], crate::PatternItemAst::Lookahead { negated: false, .. })
        );
    }

    #[test]
    fn parse_definition_assertion_without_inner_item_returns_error() {
        // Arrange.
        let source = r#"
source s from "*.s" {
  warn R forbid "allow" not followed by message "m"
}
"#;

        // Act.
        let err = parse_definition(source).unwrap_err();

        // Assert.
        assert_eq!(err.message, "expected a pattern item after 'not followed by'");
    }

    #[test]
    fn parse_definition_assertion_words_remain_valid_capture_names() {
        // Arrange.
        let source = r#"
source s from "*.s" {
  warn R forbid not:ident followed:ident by:ident message "m"
}
"#;

        // Act.
        let parsed = parse_definition(source).unwrap();
        let names: Vec<&str> = parsed.rules[0]
            .pattern
            .iter()
            .filter_map(|item| match item {
                crate::PatternItemAst::Capture { name, .. } => Some(name.as_str()),
                _ => None,
            })
            .collect();

        // Assert.
        assert_eq!(names, vec!["not", "followed", "by"]);
    }

    #[test]
    fn parse_definition_quantifiers_parse_all_any_and_none() {
        // Arrange.
        let source = r#"
source s from "*.s" {
  warn R
    forbid body:braces
    where all a in body by ";" (a != "")
      && any b in body by ";" (b == "x")
      && none c in body by ";" (c == "y")
    message "m"
}
"#;

        // Act.
        let parsed = parse_definition(source).unwrap();

        // Assert.
        assert!(matches!(
            parsed.rules[0].filter,
            Some(crate::ExprAst::And(ref left, ref right))
                if matches!(left.as_ref(), crate::ExprAst::And(_, _))
                    && matches!(right.as_ref(), crate::ExprAst::Quantify { kind: crate::QuantifierKind::None, .. })
        ));
    }

    #[test]
    fn parse_definition_item_and_item_count_parse_as_expressions() {
        // Arrange.
        let source = r#"
source s from "*.s" {
  warn R
    forbid body:braces
    where item_count(body, ";") == 2 && item(body, ";", -1) == "return"
    message "m"
}
"#;

        // Act.
        let parsed = parse_definition(source).unwrap();

        // Assert.
        assert!(matches!(
            parsed.rules[0].filter,
            Some(crate::ExprAst::And(ref left, ref right))
                if matches!(left.as_ref(), crate::ExprAst::Compare { left: inner, .. }
                    if matches!(inner.as_ref(), crate::ExprAst::ItemCount { .. }))
                    && matches!(right.as_ref(), crate::ExprAst::Compare { left: inner, .. }
                    if matches!(inner.as_ref(), crate::ExprAst::Item { .. }))
        ));
    }

    #[test]
    fn parse_definition_quantifier_and_item_words_remain_valid_captures() {
        // Arrange.
        let source = r#"
source s from "*.s" {
  warn R forbid all:ident any:ident none:ident item:ident item_count:ident where item == "x" message "m"
}
"#;

        // Act.
        let parsed = parse_definition(source).unwrap();

        // Assert.
        assert!(matches!(
            parsed.rules[0].filter,
            Some(crate::ExprAst::Compare { left: ref inner, .. })
                if matches!(inner.as_ref(), crate::ExprAst::Capture { name, .. } if name == "item")
        ));
    }

    #[test]
    fn parse_definition_reads_concat_and_format_and_resolve_expressions() {
        // Arrange.
        let source = r#"
source s from "*.s" {
  fact C match k:ident v:str
  fact R match a:ident b:ident {
    joined = a + "/" + b
    templated = format("{a}/{b}")
    expanded = resolve(b, matching s.C on (k), v, "${", "}")
  }
}
"#;

        // Act.
        let parsed = parse_definition(source).unwrap();
        let computed = &parsed.fact_decls[1].computed;

        // Assert.
        assert!(matches!(computed[0].expr, crate::ExprAst::Concat(..)));
        assert!(matches!(computed[1].expr, crate::ExprAst::Format { .. }));
        assert!(matches!(computed[2].expr, crate::ExprAst::Resolve { .. }));
    }

    #[test]
    fn parse_definition_format_and_resolve_words_remain_valid_captures() {
        // Arrange.
        let source = r#"
source s from "*.s" {
  warn R forbid format:ident resolve:ident where format == "x" message "m"
}
"#;

        // Act.
        let parsed = parse_definition(source).unwrap();

        // Assert.
        assert!(matches!(
            parsed.rules[0].filter,
            Some(crate::ExprAst::Compare { left: ref inner, .. })
                if matches!(inner.as_ref(), crate::ExprAst::Capture { name, .. } if name == "format")
        ));
    }

    #[test]
    fn parse_definition_rejects_multiple_keys_in_resolve_on_clause() {
        // Arrange.
        let source = r#"
source s from "*.s" {
  fact C match a:ident b:ident v:str
  fact R match p:str {
    out = resolve(p, matching s.C on (a, b), v)
  }
}
"#;

        // Act.
        let err = parse_definition(source).unwrap_err();

        // Assert.
        assert!(err.message.contains("')'"), "got: {}", err.message);
    }

    #[test]
    fn parse_definition_rule_tags_deduplicates_preserving_order() {
        // Arrange.
        let source = r#"
source s from "*.s" {
  warn R forbid "x" message "m" tags "security", "ci", "security"
}
"#;

        // Act.
        let parsed = parse_definition(source).unwrap();

        // Assert.
        assert_eq!(parsed.rules[0].tags, vec!["security", "ci"]);
    }

    #[test]
    fn parse_definition_empty_rule_tag_returns_error() {
        // Arrange.
        let source = r#"
source s from "*.s" {
  warn R forbid "x" message "m" tags ""
}
"#;

        // Act.
        let err = parse_definition(source).unwrap_err();

        // Assert.
        assert_eq!(err.message, "tag name cannot be empty");
    }

    #[test]
    fn parse_definition_file_tags_on_join_group_and_query_rules() {
        // Arrange.
        let source = r#"
source A from "*.a" { fact F match "x" }
source B from "*.b" { fact G match "x" }
warn J require A.F matching B.G on (file.dir) message "m" tags "join"
warn GR group A.F by (file.dir) where count() > 1 message "m" tags "group"
warn Q for each r in A.F message "m" tags "query"
"#;

        // Act.
        let parsed = super::parse_definition_file(source).unwrap();

        // Assert.
        assert_eq!(parsed.join_rules[0].tags, vec!["join"]);
        assert_eq!(parsed.group_rules[0].tags, vec!["group"]);
        assert_eq!(parsed.query_rules[0].tags, vec!["query"]);
    }

    #[test]
    fn parse_definition_file_define_only_parses_zero_and_multiple_params() {
        // Arrange.
        let source = r#"
define sep() = "/"
define join_two(a, b) = a + sep() + b
"#;

        // Act.
        let parsed = super::parse_definition_file(source).unwrap();

        // Assert.
        assert_eq!(parsed.defines.len(), 2);
        assert_eq!(parsed.defines[0].name, "sep");
        assert!(parsed.defines[0].params.is_empty());
        assert_eq!(parsed.defines[1].name, "join_two");
        let params: Vec<&str> = parsed.defines[1].params.iter().map(|p| p.value.as_str()).collect();
        assert_eq!(params, vec!["a", "b"]);
    }

    #[test]
    fn parse_definition_file_define_call_supports_chained_string_method() {
        // Arrange.
        let source = r#"
define clean(text) = text.trim()
source s from "*.s" {
  fact F per file {
    out = clean(file.name).lower()
  }
}
"#;

        // Act.
        let parsed = super::parse_definition_file(source).unwrap();

        // Assert.
        assert!(matches!(
            &parsed.source.unwrap().fact_decls[0].computed[0].expr,
            crate::ExprAst::Call {
                receiver,
                method: crate::StringMethod::Lower,
                ..
            } if matches!(
                receiver.as_ref(),
                crate::ExprAst::CallDefine { name, args, .. } if name == "clean" && args.len() == 1
            )
        ));
    }

    #[test]
    fn parse_definition_file_define_and_def_names_remain_usable_as_identifiers() {
        // Arrange.
        let source = r#"
define helper(text) = text.lower()
source s from "*.s" {
  fact define match helper:ident {
    define = helper(helper)
  }
  warn R forbid define:ident where define == "x" message "m"
}
"#;

        // Act.
        let parsed = super::parse_definition_file(source).unwrap();
        let src = parsed.source.unwrap();

        // Assert.
        assert_eq!(src.fact_decls[0].name, "define");
        assert_eq!(src.fact_decls[0].computed[0].name, "define");
        assert!(matches!(
            &src.fact_decls[0].computed[0].expr,
            crate::ExprAst::CallDefine { name, args, .. }
                if name == "helper"
                    && matches!(args.as_slice(), [crate::ExprAst::Capture { name: arg, .. }] if arg == "helper")
        ));
        assert!(matches!(
            &src.rules[0].filter,
            Some(crate::ExprAst::Compare { left, .. })
                if matches!(left.as_ref(), crate::ExprAst::Capture { name, .. } if name == "define")
        ));
    }

    #[test]
    fn parse_definition_file_files_only_is_valid() {
        // Arrange.
        let source = r#"files ProductionCode = "**/*.cs" excluding "**/obj/**", "**/bin/**""#;

        // Act.
        let parsed = super::parse_definition_file(source).unwrap();

        // Assert.
        assert_eq!(parsed.file_sets.len(), 1);
        assert_eq!(parsed.file_sets[0].name, "ProductionCode");
        assert_eq!(parsed.file_sets[0].includes, vec!["**/*.cs"]);
        assert_eq!(parsed.file_sets[0].excludes, vec!["**/obj/**", "**/bin/**"]);
    }

    #[test]
    fn parse_definition_file_source_from_file_set_preserves_reference_and_excludes() {
        // Arrange.
        let source = r#"
files ProductionCode = "**/*.cs"
source Api from ProductionCode excluding "**/Generated/**" {}
"#;

        // Act.
        let parsed = super::parse_definition_file(source).unwrap();
        let src = parsed.source.unwrap();

        // Assert.
        assert_eq!(
            src.file_set.as_ref().map(|lit| lit.value.as_str()),
            Some("ProductionCode")
        );
        assert!(src.includes.is_empty());
        assert_eq!(src.excludes, vec!["**/Generated/**"]);
    }

    #[test]
    fn parse_definition_file_source_mixing_file_set_and_glob_reports_comma_span() {
        // Arrange.
        let source = r#"source Api from ProductionCode, "**/*.cs" {}"#;

        // Act.
        let err = super::parse_definition_file(source).unwrap_err();

        // Assert.
        assert_eq!(err.message, "expected '{', found ','");
        assert_eq!(err.span, crate::Span::new(30, 31));
    }

    #[test]
    fn parse_definition_file_files_remains_usable_as_capture_field_and_fact_name() {
        // Arrange.
        let source = r#"
source s from "*.s" {
  fact files match files:ident {
    files = files
  }
  warn R for each f in files where f.files == "x" message "{f.files}"
}
"#;

        // Act.
        let parsed = super::parse_definition_file(source).unwrap();
        let src = parsed.source.unwrap();

        // Assert.
        assert_eq!(src.fact_decls[0].name, "files");
        assert_eq!(src.fact_decls[0].computed[0].name, "files");
        assert_eq!(src.fact_rules[0].fact_name, "files");
    }
}
