// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parser methods for filter, computed-field, and cross-fact expressions.
use super::super::{CmpOp, DefParseError, ExprAst, PatternItemAst, QuantifierKind, StringMethod};
use super::Parser;
use crate::{DefToken, DefTokenKind, Span};

impl<'a> Parser<'a> {
    pub(super) fn parse_expr_or(&mut self) -> Result<ExprAst, DefParseError> {
        let mut left = self.parse_expr_and()?;

        while self.peek().is_some_and(|token| token.kind == DefTokenKind::OrOr) {
            self.cursor += 1;

            let right = self.parse_expr_and()?;

            left = ExprAst::Or(Box::new(left), Box::new(right));
        }

        Ok(left)
    }

    pub(super) fn parse_expr_and(&mut self) -> Result<ExprAst, DefParseError> {
        let mut left = self.parse_expr_cmp()?;

        while self.peek().is_some_and(|token| token.kind == DefTokenKind::AndAnd) {
            self.cursor += 1;

            let right = self.parse_expr_cmp()?;

            left = ExprAst::And(Box::new(left), Box::new(right));
        }

        Ok(left)
    }

    pub(super) fn parse_expr_cmp(&mut self) -> Result<ExprAst, DefParseError> {
        let left = self.parse_expr_concat()?;

        if let ExprAst::Capture { ref name, span } = left
            && let Some(negated) = self.try_parse_contains_keyword()?
        {
            return self.parse_contains_expr(name.clone(), span, negated);
        }

        if let Some(negated) = self.try_parse_in_keyword()? {
            return self.parse_in_items(left, negated);
        }

        let Some(op) = self.peek_cmp_op() else {
            return Ok(left);
        };

        self.cursor += 1;

        let right = self.parse_expr_concat()?;

        Ok(ExprAst::Compare {
            op,
            left: Box::new(left),
            right: Box::new(right),
        })
    }

    fn peek_cmp_op(&self) -> Option<CmpOp> {
        match self.peek().map(|token| token.kind) {
            Some(DefTokenKind::EqEq) => Some(CmpOp::Eq),
            Some(DefTokenKind::BangEq) => Some(CmpOp::NotEq),
            Some(DefTokenKind::Lt) => Some(CmpOp::Lt),
            Some(DefTokenKind::LtEq) => Some(CmpOp::LtEq),
            Some(DefTokenKind::Gt) => Some(CmpOp::Gt),
            Some(DefTokenKind::GtEq) => Some(CmpOp::GtEq),
            _ => None,
        }
    }

    fn parse_contains_expr(
        &mut self,
        target: String,
        target_span: Span,
        negated: bool,
    ) -> Result<ExprAst, DefParseError> {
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

        Ok(ExprAst::Contains {
            target,
            target_span,
            pattern,
            negated,
        })
    }

    pub(super) fn parse_expr_concat(&mut self) -> Result<ExprAst, DefParseError> {
        let mut left = self.parse_expr_unary()?;

        while let Some(token) = self.peek().copied() {
            if !self.is_concat_op(token) {
                break;
            }

            left = self.parse_concat_step(token, left)?;
        }

        Ok(left)
    }

    fn is_concat_op(&self, token: DefToken) -> bool {
        matches!(token.kind, DefTokenKind::Plus | DefTokenKind::Minus)
            || (token.kind == DefTokenKind::Number && token.span.slice(self.source).starts_with('-'))
    }

    fn parse_concat_step(&mut self, token: DefToken, left: ExprAst) -> Result<ExprAst, DefParseError> {
        match token.kind {
            DefTokenKind::Plus => {
                self.cursor += 1;

                let right = self.parse_expr_unary()?;

                Ok(ExprAst::Concat(Box::new(left), Box::new(right)))
            }
            DefTokenKind::Minus => {
                self.cursor += 1;

                let right = self.parse_expr_unary()?;

                Ok(ExprAst::Sub(Box::new(left), Box::new(right)))
            }
            // The lexer attaches '-' to immediately following digits, so `a -1` and `a-1`
            // arrive as `[Ident("a"), Number("-1")]` rather than `[Ident, Minus, Number]`.
            _ => {
                let raw = token.span.slice(self.source);
                let magnitude = raw[1..]
                    .parse::<i64>()
                    .map_err(|_| DefParseError::new(format!("invalid integer literal '{raw}'"), token.span))?;

                self.cursor += 1;

                Ok(ExprAst::Sub(Box::new(left), Box::new(ExprAst::Int(magnitude))))
            }
        }
    }

    pub(super) fn try_parse_in_keyword(&mut self) -> Result<Option<bool>, DefParseError> {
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

    pub(super) fn parse_in_items(&mut self, value: ExprAst, negated: bool) -> Result<ExprAst, DefParseError> {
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

    pub(super) fn try_parse_contains_keyword(&mut self) -> Result<Option<bool>, DefParseError> {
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

    pub(super) fn parse_expr_unary(&mut self) -> Result<ExprAst, DefParseError> {
        if self.peek().is_some_and(|token| token.kind == DefTokenKind::Bang) {
            self.cursor += 1;

            return Ok(ExprAst::Not(Box::new(self.parse_expr_unary()?)));
        }

        self.parse_expr_postfix()
    }

    pub(super) fn parse_expr_postfix(&mut self) -> Result<ExprAst, DefParseError> {
        let mut expr = self.parse_expr_primary()?;

        while self.peek().is_some_and(|token| token.kind == DefTokenKind::Dot) {
            expr = self.parse_method_call(expr)?;
        }

        Ok(expr)
    }

    fn parse_method_call(&mut self, receiver: ExprAst) -> Result<ExprAst, DefParseError> {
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

        Ok(ExprAst::Call {
            receiver: Box::new(receiver),
            method,
            args,
            span: method_tok.span,
        })
    }

    pub(super) fn parse_expr_primary(&mut self) -> Result<ExprAst, DefParseError> {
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
            DefTokenKind::Ident => self.parse_expr_ident(token),
            _ => Err(DefParseError::new(
                format!("expected an expression, found '{}'", token.span.slice(self.source)),
                token.span,
            )),
        }
    }

    pub(super) fn parse_expr_ident(&mut self, token: DefToken) -> Result<ExprAst, DefParseError> {
        self.cursor += 1;

        let text = token.span.slice(self.source);
        let starts_call = self.peek().is_some_and(|tok| tok.kind == DefTokenKind::OpenParen);

        match text {
            "true" => Ok(ExprAst::Bool(true)),
            "false" => Ok(ExprAst::Bool(false)),
            "count" if starts_call => self.parse_count_expr(token.span),
            "sum" if starts_call => self.parse_sum_expr(token.span),
            "exists" if self.starts_join_relation() => Ok(ExprAst::ExistsFact {
                query: self.parse_cross_fact_query()?,
            }),
            "lookup" if starts_call => self.parse_lookup_fact_expr(),
            "format" if starts_call => self.parse_format_expr(),
            "resolve" if starts_call => self.parse_resolve_expr(),
            "all" | "any" | "none" if self.starts_quantifier() => self.parse_quantify_ident(text),
            "item" if starts_call => self.parse_item_expr(),
            "item_count" if starts_call => self.parse_item_count_expr(),
            "has_comment" if starts_call => self.parse_has_comment_expr(),
            _ if starts_call => self.parse_define_call(text.to_string(), token.span),
            _ => {
                let (name, span) = self.read_dotted_field_suffix(text.to_string(), token.span);

                Ok(ExprAst::Capture { name, span })
            }
        }
    }

    fn starts_quantifier(&self) -> bool {
        self.peek_at_is_kind(0, DefTokenKind::Ident) && self.peek_at_is_keyword(1, "in")
    }

    fn parse_quantify_ident(&mut self, text: &str) -> Result<ExprAst, DefParseError> {
        let kind = match text {
            "all" => QuantifierKind::All,
            "any" => QuantifierKind::Any,
            _ => QuantifierKind::None,
        };

        self.parse_quantify_expr(kind)
    }

    pub(super) fn read_dotted_field_suffix(&mut self, mut name: String, mut span: Span) -> (String, Span) {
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

    pub(super) fn parse_count_expr(&mut self, span: Span) -> Result<ExprAst, DefParseError> {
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

    pub(super) fn parse_sum_expr(&mut self, span: Span) -> Result<ExprAst, DefParseError> {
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

    pub(super) fn parse_lookup_fact_expr(&mut self) -> Result<ExprAst, DefParseError> {
        self.expect_kind(DefTokenKind::OpenParen, "'('")?;

        let query = self.parse_cross_fact_query()?;

        self.expect_kind(DefTokenKind::Comma, "','")?;

        let field = self.parse_dotted_key()?;

        self.expect_kind(DefTokenKind::CloseParen, "')'")?;

        Ok(ExprAst::LookupFact { query, field })
    }

    pub(super) fn parse_format_expr(&mut self) -> Result<ExprAst, DefParseError> {
        self.expect_kind(DefTokenKind::OpenParen, "'('")?;

        let template = self.expect_literal("a format template string")?;

        self.expect_kind(DefTokenKind::CloseParen, "')'")?;

        Ok(ExprAst::Format { template })
    }

    pub(super) fn parse_resolve_expr(&mut self) -> Result<ExprAst, DefParseError> {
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

    pub(super) fn parse_quantify_expr(&mut self, kind: QuantifierKind) -> Result<ExprAst, DefParseError> {
        let var_tok = self.expect_kind(DefTokenKind::Ident, "a loop variable name")?;

        self.expect_keyword("in")?;

        let target_tok = self.expect_kind(DefTokenKind::Ident, "a capture or field name")?;
        let target = self
            .read_dotted_field_suffix(target_tok.span.slice(self.source).to_string(), target_tok.span)
            .0;

        if self.peek_is_keyword("matching") {
            return self.parse_quantify_pattern_tail(kind, var_tok.span, target, target_tok.span);
        }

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

    fn parse_quantify_pattern_tail(
        &mut self,
        kind: QuantifierKind,
        var_span: Span,
        target: String,
        target_span: Span,
    ) -> Result<ExprAst, DefParseError> {
        self.expect_keyword("matching")?;

        let open_tok = self.expect_kind(DefTokenKind::OpenParen, "'('")?;
        let sub = self.parse_pattern_alt()?;
        let close_tok = self.expect_kind(DefTokenKind::CloseParen, "')'")?;
        let pattern = match sub {
            PatternItemAst::Seq(items) => items,
            other => vec![other],
        };

        self.expect_kind(DefTokenKind::OpenParen, "'('")?;

        let predicate = self.parse_expr_or()?;

        self.expect_kind(DefTokenKind::CloseParen, "')'")?;

        Ok(ExprAst::QuantifyPattern {
            kind,
            var: var_span.slice(self.source).to_string(),
            target,
            target_span,
            pattern,
            pattern_span: Span::new(open_tok.span.start, close_tok.span.end),
            predicate: Box::new(predicate),
        })
    }

    pub(super) fn parse_item_expr(&mut self) -> Result<ExprAst, DefParseError> {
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

    pub(super) fn parse_item_count_expr(&mut self) -> Result<ExprAst, DefParseError> {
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

    pub(super) fn parse_has_comment_expr(&mut self) -> Result<ExprAst, DefParseError> {
        self.expect_kind(DefTokenKind::OpenParen, "'('")?;

        let target_tok = self.expect_kind(DefTokenKind::Ident, "a capture or field name")?;
        let target = self
            .read_dotted_field_suffix(target_tok.span.slice(self.source).to_string(), target_tok.span)
            .0;

        self.expect_kind(DefTokenKind::CloseParen, "')'")?;

        Ok(ExprAst::HasComment {
            target,
            target_span: target_tok.span,
        })
    }

    pub(super) fn parse_define_call(&mut self, name: String, span: Span) -> Result<ExprAst, DefParseError> {
        self.expect_kind(DefTokenKind::OpenParen, "'('")?;

        let mut args = Vec::new();

        while !self.peek().is_some_and(|tok| tok.kind == DefTokenKind::CloseParen) {
            args.push(self.parse_expr_or()?);

            if !self.peek().is_some_and(|tok| tok.kind == DefTokenKind::Comma) {
                break;
            }

            self.cursor += 1;
        }

        self.expect_kind(DefTokenKind::CloseParen, "')'")?;

        Ok(ExprAst::CallDefine { name, span, args })
    }
}
