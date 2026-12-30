// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Hand-written recursive-descent parser for `.rspot` definition files.
mod expr;
mod pattern;
mod rules;
mod source;
mod test_block;
#[cfg(test)]
mod tests;

use super::{
    CommentSpecAst, DefParseError, DefinitionAst, FactDeclAst, FactRuleAst, GroupRuleAst, InterpSpecAst, JoinRuleAst,
    LiteralAst, MultiTestAst, PatternDeclAst, QueryRuleAst, RequireAnyRuleAst, RuleAst, SourceAst, StringSpecAst,
    TestAst, TokenDeclAst, UniqueRuleAst,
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
    let mut file = ParsedFile::default();

    while parse_top_level_item(&mut parser, &mut file)? {}

    parser.expect_eof()?;

    if file.is_empty() {
        return Err(DefParseError::new(
            "expected 'source', 'define', 'files', 'pattern', or 'import'",
            parser.eof_span(),
        ));
    }

    Ok(file.into_ast())
}

#[derive(Default)]
struct ParsedFile {
    imports: Vec<LiteralAst>,
    defines: Vec<super::DefineDeclAst>,
    file_sets: Vec<super::FileSetDeclAst>,
    patterns: Vec<PatternDeclAst>,
    sources: Vec<SourceAst>,
    derive_rules: Vec<super::DeriveRuleAst>,
    join_rules: Vec<JoinRuleAst>,
    group_rules: Vec<GroupRuleAst>,
    query_rules: Vec<QueryRuleAst>,
    require_any_rules: Vec<RequireAnyRuleAst>,
    tests: Vec<TestAst>,
    multi_tests: Vec<MultiTestAst>,
}

impl ParsedFile {
    fn is_empty(&self) -> bool {
        self.imports.is_empty()
            && self.defines.is_empty()
            && self.file_sets.is_empty()
            && self.patterns.is_empty()
            && self.sources.is_empty()
    }

    fn into_ast(self) -> DefinitionAst {
        let mut sources = self.sources.into_iter();

        DefinitionAst {
            imports: self.imports,
            defines: self.defines,
            file_sets: self.file_sets,
            patterns: self.patterns,
            source: sources.next(),
            extra_sources: sources.collect(),
            derive_rules: self.derive_rules,
            join_rules: self.join_rules,
            group_rules: self.group_rules,
            query_rules: self.query_rules,
            require_any_rules: self.require_any_rules,
            tests: self.tests,
            multi_tests: self.multi_tests,
        }
    }
}

fn parse_top_level_item(parser: &mut Parser<'_>, file: &mut ParsedFile) -> Result<bool, DefParseError> {
    let Some(token) = parser.peek() else {
        return Ok(false);
    };

    if token.kind != DefTokenKind::Ident {
        return Ok(false);
    }

    match token.span.slice(parser.source) {
        "import" => file.imports.push(parser.parse_import()?),
        "define" => file.defines.push(parser.parse_define_decl()?),
        "files" => file.file_sets.push(parser.parse_file_set_decl()?),
        "pattern" => file.patterns.push(parser.parse_top_level_pattern_decl()?),
        "source" => file.sources.push(parser.parse_source()?),
        "derive" => file.derive_rules.push(parser.parse_derive_rule()?),
        "error" | "warn" | "info" => parse_top_level_rule(parser, file)?,
        "test" => push_parsed_test(parser.parse_test()?, file),
        _ => return Ok(false),
    }

    Ok(true)
}

fn push_parsed_test(test: ParsedTest, file: &mut ParsedFile) {
    match test {
        ParsedTest::Single(test) => file.tests.push(test),
        ParsedTest::Multi(test) => file.multi_tests.push(test),
    }
}

fn parse_top_level_rule(parser: &mut Parser<'_>, file: &mut ParsedFile) -> Result<(), DefParseError> {
    if parser.peek_at_is_keyword(2, "group") {
        file.group_rules.push(parser.parse_group_rule()?);
    } else if parser.peek_at_is_keyword(2, "for") {
        file.query_rules.push(parser.parse_query_rule()?);
    } else if parser.peek_at_is_keyword(2, "require") && parser.peek_at_is_keyword(3, "any") {
        file.require_any_rules.push(parser.parse_require_any_rule()?);
    } else {
        file.join_rules.push(parser.parse_join_rule()?);
    }

    Ok(())
}

pub(super) enum ParsedTest {
    Single(TestAst),
    Multi(MultiTestAst),
}

pub(super) struct ParsedString {
    pub(super) value: String,
    pub(super) span: Span,
}

pub(super) enum ParsedRule {
    Pattern(RuleAst),
    Fact(FactRuleAst),
    Unique(UniqueRuleAst),
}

#[derive(Default)]
pub(super) struct SourceBody {
    presets: Vec<String>,
    pub(super) comments: Vec<CommentSpecAst>,
    pub(super) comment_exceptions: Vec<CommentSpecAst>,
    pub(super) strings: Vec<StringSpecAst>,
    pub(super) interpolations: Vec<InterpSpecAst>,
    pub(super) token_decls: Vec<TokenDeclAst>,
    pub(super) pattern_decls: Vec<PatternDeclAst>,
    pub(super) fact_decls: Vec<FactDeclAst>,
    pub(super) rules: Vec<RuleAst>,
    pub(super) fact_rules: Vec<FactRuleAst>,
    pub(super) unique_rules: Vec<UniqueRuleAst>,
}

pub(super) struct Parser<'a> {
    pub(super) source: &'a str,
    pub(super) tokens: &'a [DefToken],
    pub(super) cursor: usize,
    pub(super) in_top_level_pattern: bool,
}

impl<'a> Parser<'a> {
    fn new(source: &'a str, tokens: &'a [DefToken]) -> Self {
        Self {
            source,
            tokens,
            cursor: 0,
            in_top_level_pattern: false,
        }
    }

    pub(super) fn parse_severity(&mut self) -> Result<Severity, DefParseError> {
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

    pub(super) fn expect_keyword(&mut self, expected: &str) -> Result<Span, DefParseError> {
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

    pub(super) fn expect_string(&mut self, label: &str) -> Result<ParsedString, DefParseError> {
        let token = self.expect_kind(DefTokenKind::String, label)?;
        let raw = token.span.slice(self.source);

        Ok(ParsedString {
            value: unescape_string(raw),
            span: token.span,
        })
    }

    pub(super) fn expect_kind(&mut self, kind: DefTokenKind, label: &str) -> Result<DefToken, DefParseError> {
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

    pub(super) fn consume_optional_semicolon(&mut self) {
        if self.peek().is_some_and(|token| token.kind == DefTokenKind::Semicolon) {
            self.cursor += 1;
        }
    }

    pub(super) fn peek_is_keyword(&self, expected: &str) -> bool {
        self.peek_at_is_keyword(0, expected)
    }

    pub(super) fn peek_at_is_keyword(&self, offset: usize, expected: &str) -> bool {
        self.tokens
            .get(self.cursor + offset)
            .is_some_and(|token| token.kind == DefTokenKind::Ident && token.span.slice(self.source) == expected)
    }

    pub(super) fn peek_at_is_kind(&self, offset: usize, kind: DefTokenKind) -> bool {
        self.tokens
            .get(self.cursor + offset)
            .is_some_and(|token| token.kind == kind)
    }

    pub(super) fn expect_eof(&self) -> Result<(), DefParseError> {
        if let Some(token) = self.peek() {
            let found = token.span.slice(self.source);

            return Err(DefParseError::new(
                format!("unexpected trailing token '{found}'"),
                token.span,
            ));
        }

        Ok(())
    }

    pub(super) fn peek(&self) -> Option<&DefToken> {
        self.tokens.get(self.cursor)
    }

    pub(super) fn eof_span(&self) -> Span {
        let eof = u32::try_from(self.source.len()).expect("definition file exceeds 4 GiB");

        Span::new(eof, eof)
    }

    pub(super) fn expect_literal(&mut self, label: &str) -> Result<LiteralAst, DefParseError> {
        let parsed = self.expect_string(label)?;

        Ok(LiteralAst {
            value: parsed.value,
            span: parsed.span,
        })
    }

    pub(super) fn parse_string_list(&mut self, label: &str) -> Result<Vec<String>, DefParseError> {
        let mut items = vec![self.expect_string(label)?.value];

        while self.peek().is_some_and(|token| token.kind == DefTokenKind::Comma) {
            self.expect_kind(DefTokenKind::Comma, "','")?;

            items.push(self.expect_string(label)?.value);
        }

        Ok(items)
    }
}

pub(super) fn unescape_char(raw: &str, span: Span) -> Result<char, DefParseError> {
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

pub(super) fn unescape_string(raw: &str) -> String {
    let inner = &raw[1..raw.len() - 1];
    let mut result = String::with_capacity(inner.len());
    let mut chars = inner.chars();

    while let Some(ch) = chars.next() {
        if ch != '\\' {
            result.push(ch);

            continue;
        }

        push_escape(chars.next(), &mut result);
    }

    result
}

fn push_escape(escaped: Option<char>, result: &mut String) {
    match escaped {
        Some('n') => result.push('\n'),
        Some('r') => result.push('\r'),
        Some('t') => result.push('\t'),
        Some('"') => result.push('"'),
        Some('\\') | None => result.push('\\'),
        Some(other) => {
            result.push('\\');
            result.push(other);
        }
    }
}
