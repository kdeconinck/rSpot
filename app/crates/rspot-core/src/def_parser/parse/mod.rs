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
                parse_top_level_rule(
                    &mut parser,
                    &mut group_rules,
                    &mut query_rules,
                    &mut require_any_rules,
                    &mut join_rules,
                )?;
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

fn parse_top_level_rule(
    parser: &mut Parser<'_>,
    group_rules: &mut Vec<GroupRuleAst>,
    query_rules: &mut Vec<QueryRuleAst>,
    require_any_rules: &mut Vec<RequireAnyRuleAst>,
    join_rules: &mut Vec<JoinRuleAst>,
) -> Result<(), DefParseError> {
    if parser.peek_at_is_keyword(2, "group") {
        group_rules.push(parser.parse_group_rule()?);
    } else if parser.peek_at_is_keyword(2, "for") {
        query_rules.push(parser.parse_query_rule()?);
    } else if parser.peek_at_is_keyword(2, "require") && parser.peek_at_is_keyword(3, "any") {
        require_any_rules.push(parser.parse_require_any_rule()?);
    } else {
        join_rules.push(parser.parse_join_rule()?);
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
}

impl<'a> Parser<'a> {
    fn new(source: &'a str, tokens: &'a [DefToken]) -> Self {
        Self {
            source,
            tokens,
            cursor: 0,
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
