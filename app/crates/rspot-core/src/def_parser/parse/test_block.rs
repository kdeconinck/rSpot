// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parser methods for inline `test` blocks and expectations.
use super::super::dedent::dedent_triple_string;
use super::super::{DefParseError, MultiTestAst, TestAst, TestExpectAst, TestFileAst};
use super::{ParsedTest, Parser};
use crate::DefTokenKind;

impl<'a> Parser<'a> {
    pub(super) fn parse_test(&mut self) -> Result<ParsedTest, DefParseError> {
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
        let expected_fix = self.parse_optional_expected_fix(&expect)?;

        Ok(ParsedTest::Single(TestAst {
            name: name.value,
            source_name: source_token.span.slice(self.source).to_string(),
            source_span: source_token.span,
            input,
            expect,
            expected_fix,
        }))
    }

    fn parse_optional_expected_fix(&mut self, expect: &TestExpectAst) -> Result<Option<String>, DefParseError> {
        if !self.peek_is_keyword("fix") {
            return Ok(None);
        }

        let span = self.expect_keyword("fix")?;

        if matches!(expect, TestExpectAst::None) {
            return Err(DefParseError::new("'fix' cannot be combined with 'expect none'", span));
        }

        let expected = self.expect_template_literal("an expected fixed snippet")?;

        Ok(Some(expected.value))
    }

    pub(super) fn parse_multi_test(&mut self, name: String) -> Result<MultiTestAst, DefParseError> {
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

    pub(super) fn parse_expect(&mut self) -> Result<TestExpectAst, DefParseError> {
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
}
