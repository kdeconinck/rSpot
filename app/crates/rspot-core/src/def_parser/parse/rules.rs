// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parser methods for `derive`, `join`, `group`, `query`, `require any`, and rule clauses.
use super::super::{
    CrossFactQueryAst, DefParseError, DeriveRuleAst, DerivedJoinKind, DerivedKeyPairAst, ExprAst, FactRefAst,
    FactRuleAst, FixActionAst, FixAst, GroupRuleAst, JoinExemptionAst, JoinKind, JoinRelation, JoinRuleAst, LiteralAst,
    QueryRuleAst, RequireAnyRuleAst, RuleAst, UniqueRuleAst,
};

use super::{ParsedRule, Parser};
use crate::{DefToken, DefTokenKind, Severity, Span};

impl<'a> Parser<'a> {
    pub(super) fn parse_derive_rule(&mut self) -> Result<DeriveRuleAst, DefParseError> {
        self.expect_keyword("derive")?;

        let output = self.parse_fact_ref()?;

        self.expect_keyword("from")?;

        let left = self.parse_fact_ref()?;

        if self.peek_is_keyword("union") {
            return self.parse_union_derive_rule(output, left);
        }

        let (kind, right) = self.parse_derive_join_target(&left)?;
        let (alias, alias_span, on) = self.parse_derive_alias_and_keys(kind, &right)?;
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

    fn parse_derive_alias_and_keys(
        &mut self,
        kind: DerivedJoinKind,
        right: &FactRefAst,
    ) -> Result<(String, Span, Vec<DerivedKeyPairAst>), DefParseError> {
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

        Ok((alias, alias_span, on))
    }

    pub(super) fn parse_union_derive_rule(
        &mut self,
        output: FactRefAst,
        left: FactRefAst,
    ) -> Result<DeriveRuleAst, DefParseError> {
        let mut unions = Vec::new();

        while self.peek_is_keyword("union") {
            self.expect_keyword("union")?;

            unions.push(self.parse_fact_ref()?);
        }

        let filter = self.parse_optional_where()?;
        let computed = self.parse_optional_computed_fields()?;

        Ok(DeriveRuleAst {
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
        })
    }

    pub(super) fn parse_derive_join_target(
        &mut self,
        left: &FactRefAst,
    ) -> Result<(DerivedJoinKind, FactRefAst), DefParseError> {
        if self.peek_is_keyword("transitive") {
            self.expect_keyword("transitive")?;

            return Ok((DerivedJoinKind::Transitive, left.clone()));
        }

        if self.peek_is_keyword("left") {
            self.expect_keyword("left")?;
            self.expect_keyword("join")?;

            return Ok((DerivedJoinKind::Left, self.parse_fact_ref()?));
        }

        self.expect_keyword("join")?;

        Ok((DerivedJoinKind::Inner, self.parse_fact_ref()?))
    }

    pub(super) fn parse_derive_alias(&mut self) -> Result<(String, Span), DefParseError> {
        self.expect_keyword("as")?;

        let alias_tok = self.expect_kind(DefTokenKind::Ident, "an alias name")?;

        Ok((alias_tok.span.slice(self.source).to_string(), alias_tok.span))
    }

    pub(super) fn parse_optional_max_depth(&mut self, kind: DerivedJoinKind) -> Result<Option<u32>, DefParseError> {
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

    pub(super) fn parse_key_pair_list(&mut self) -> Result<Vec<DerivedKeyPairAst>, DefParseError> {
        self.expect_kind(DefTokenKind::OpenParen, "'('")?;

        let mut pairs = vec![self.parse_key_pair()?];

        while self.peek().is_some_and(|token| token.kind == DefTokenKind::Comma) {
            self.expect_kind(DefTokenKind::Comma, "','")?;

            pairs.push(self.parse_key_pair()?);
        }

        self.expect_kind(DefTokenKind::CloseParen, "')'")?;

        Ok(pairs)
    }

    pub(super) fn parse_key_pair(&mut self) -> Result<DerivedKeyPairAst, DefParseError> {
        let left = self.parse_dotted_key()?;
        let right = if self.peek().is_some_and(|token| token.kind == DefTokenKind::EqEq) {
            self.cursor += 1;
            self.parse_dotted_key()?
        } else {
            left.clone()
        };

        Ok(DerivedKeyPairAst { left, right })
    }

    pub(super) fn parse_require_any_rule(&mut self) -> Result<RequireAnyRuleAst, DefParseError> {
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

    pub(super) fn parse_query_rule(&mut self) -> Result<QueryRuleAst, DefParseError> {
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

    pub(super) fn parse_group_rule(&mut self) -> Result<GroupRuleAst, DefParseError> {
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

    pub(super) fn parse_join_rule(&mut self) -> Result<JoinRuleAst, DefParseError> {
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

    pub(super) fn parse_join_relation(&mut self) -> Result<(JoinRelation, FactRefAst, Vec<LiteralAst>), DefParseError> {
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

    pub(super) fn parse_cross_fact_query(&mut self) -> Result<CrossFactQueryAst, DefParseError> {
        if let Some((relation, target)) = self.try_parse_positional_relation()? {
            return Ok(CrossFactQueryAst {
                relation,
                target,
                on: Vec::new(),
            });
        }

        self.expect_keyword("matching")?;

        let target = self.parse_fact_ref()?;

        self.expect_keyword("on")?;

        let on = self.parse_key_pair_list()?;

        Ok(CrossFactQueryAst {
            relation: JoinRelation::Matching,
            target,
            on,
        })
    }

    fn try_parse_positional_relation(&mut self) -> Result<Option<(JoinRelation, FactRefAst)>, DefParseError> {
        let relation = if self.peek_is_keyword("within") {
            self.expect_keyword("within")?;

            JoinRelation::Within
        } else if self.peek_is_keyword("before") {
            self.expect_keyword("before")?;

            JoinRelation::Before
        } else if self.peek_is_keyword("after") {
            self.expect_keyword("after")?;

            JoinRelation::After
        } else if self.peek_is_keyword("same") {
            self.expect_keyword("same")?;
            self.expect_keyword("line")?;
            self.expect_keyword("as")?;

            JoinRelation::SameLine
        } else if self.peek_is_keyword("adjacent") {
            self.expect_keyword("adjacent")?;
            self.expect_keyword("to")?;

            JoinRelation::Adjacent
        } else {
            return Ok(None);
        };

        Ok(Some((relation, self.parse_fact_ref()?)))
    }

    pub(super) fn starts_join_relation(&self) -> bool {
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

    pub(super) fn parse_join_exemptions(&mut self) -> Result<Vec<JoinExemptionAst>, DefParseError> {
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

    pub(super) fn parse_fact_ref(&mut self) -> Result<FactRefAst, DefParseError> {
        let source_tok = self.expect_kind(DefTokenKind::Ident, "a source name")?;

        self.expect_kind(DefTokenKind::Dot, "'.'")?;

        let fact_tok = self.expect_kind(DefTokenKind::Ident, "a fact name")?;

        Ok(FactRefAst {
            source_name: source_tok.span.slice(self.source).to_string(),
            fact_name: fact_tok.span.slice(self.source).to_string(),
            span: source_tok.span.merge(fact_tok.span),
        })
    }

    pub(super) fn parse_dotted_key_list(&mut self) -> Result<Vec<LiteralAst>, DefParseError> {
        self.expect_kind(DefTokenKind::OpenParen, "'('")?;

        let mut keys = vec![self.parse_dotted_key()?];

        while self.peek().is_some_and(|token| token.kind == DefTokenKind::Comma) {
            self.expect_kind(DefTokenKind::Comma, "','")?;

            keys.push(self.parse_dotted_key()?);
        }

        self.expect_kind(DefTokenKind::CloseParen, "')'")?;

        Ok(keys)
    }

    pub(super) fn parse_dotted_key(&mut self) -> Result<LiteralAst, DefParseError> {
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

    pub(super) fn parse_rule(&mut self) -> Result<ParsedRule, DefParseError> {
        let severity = self.parse_severity()?;
        let id_token = self.expect_kind(DefTokenKind::Ident, "a rule identifier")?;

        if self.peek_is_keyword("for") {
            return self.parse_fact_rule_body(severity, id_token);
        }

        if self.peek_is_keyword("unique") {
            return self.parse_unique_rule_body(severity, id_token);
        }

        self.parse_forbid_rule_body(severity, id_token)
    }

    pub(super) fn parse_fact_rule_body(
        &mut self,
        severity: Severity,
        id_token: DefToken,
    ) -> Result<ParsedRule, DefParseError> {
        self.expect_keyword("for")?;
        self.expect_keyword("each")?;

        let var_tok = self.expect_kind(DefTokenKind::Ident, "a loop variable name")?;

        self.expect_keyword("in")?;

        let fact_tok = self.expect_kind(DefTokenKind::Ident, "a fact name")?;
        let filter = self.parse_optional_where()?;
        let excludes = self.parse_optional_excludes()?;
        let (message, why) = self.parse_message_and_why()?;
        let tags = self.parse_optional_tags()?;

        Ok(ParsedRule::Fact(FactRuleAst {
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
        }))
    }

    pub(super) fn parse_unique_rule_body(
        &mut self,
        severity: Severity,
        id_token: DefToken,
    ) -> Result<ParsedRule, DefParseError> {
        self.expect_keyword("unique")?;

        let fact_tok = self.expect_kind(DefTokenKind::Ident, "a fact name")?;

        self.expect_keyword("by")?;

        let keys = self.parse_dotted_key_list()?;
        let excludes = self.parse_optional_excludes()?;
        let (message, why) = self.parse_message_and_why()?;
        let tags = self.parse_optional_tags()?;

        Ok(ParsedRule::Unique(UniqueRuleAst {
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
        }))
    }

    pub(super) fn parse_forbid_rule_body(
        &mut self,
        severity: Severity,
        id_token: DefToken,
    ) -> Result<ParsedRule, DefParseError> {
        self.expect_keyword("forbid")?;

        let pattern = self.parse_forbid_pattern()?;
        let inner_match = self.parse_optional_inner_match()?;
        let filter = self.parse_optional_where()?;
        let excludes = self.parse_optional_excludes()?;
        let report = self.parse_optional_report()?;
        let (message, why) = self.parse_message_and_why()?;
        let fix = self.parse_optional_fix()?;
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
            fix,
            tags,
        }))
    }

    pub(super) fn parse_optional_where(&mut self) -> Result<Option<ExprAst>, DefParseError> {
        if !self.peek_is_keyword("where") {
            return Ok(None);
        }

        self.expect_keyword("where")?;
        self.parse_expr_or().map(Some)
    }

    pub(super) fn parse_optional_report(&mut self) -> Result<Option<LiteralAst>, DefParseError> {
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

    pub(super) fn parse_message_and_why(&mut self) -> Result<(LiteralAst, Option<LiteralAst>), DefParseError> {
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

    pub(super) fn parse_optional_fix(&mut self) -> Result<Option<FixAst>, DefParseError> {
        if !self.peek_is_keyword("fix") {
            return Ok(None);
        }

        let span = self.expect_keyword("fix")?;
        let action = self.parse_fix_action()?;

        Ok(Some(FixAst { action, span }))
    }

    fn parse_fix_action(&mut self) -> Result<FixActionAst, DefParseError> {
        if self.starts_template_literal() {
            let template = self.expect_template_literal("a fix template string")?;

            return Ok(FixActionAst::Replace { target: None, template });
        }

        // Check `<capture> with <template>` first so captures named `delete`/`before`/`after` keep working.
        if self.peek_at_is_keyword(1, "with") {
            let target = self.expect_fix_target()?;

            self.expect_keyword("with")?;

            let template = self.expect_template_literal("a fix template string")?;

            return Ok(FixActionAst::Replace {
                target: Some(target),
                template,
            });
        }

        if self.peek_is_keyword("delete") {
            self.cursor += 1;

            let target = self.parse_optional_delete_target();

            return Ok(FixActionAst::Delete { target });
        }

        if self.peek_is_keyword("before") {
            self.cursor += 1;

            let (target, template) = self.parse_insert_fix_args()?;

            return Ok(FixActionAst::Before { target, template });
        }

        if self.peek_is_keyword("after") {
            self.cursor += 1;

            let (target, template) = self.parse_insert_fix_args()?;

            return Ok(FixActionAst::After { target, template });
        }

        let target = self.expect_fix_target()?;

        self.expect_keyword("with")?;

        let template = self.expect_template_literal("a fix template string")?;

        Ok(FixActionAst::Replace {
            target: Some(target),
            template,
        })
    }

    fn parse_insert_fix_args(&mut self) -> Result<(Option<LiteralAst>, LiteralAst), DefParseError> {
        let target = if self.starts_template_literal() {
            None
        } else {
            Some(self.expect_fix_target()?)
        };

        let template = self.expect_template_literal("a fix template string")?;

        Ok((target, template))
    }

    fn parse_optional_delete_target(&mut self) -> Option<LiteralAst> {
        let token = self.peek().copied()?;

        if token.kind != DefTokenKind::Ident {
            return None;
        }

        let text = token.span.slice(self.source);

        if is_fix_delete_terminator(text) {
            return None;
        }

        self.cursor += 1;

        Some(LiteralAst {
            value: text.to_string(),
            span: token.span,
        })
    }

    fn expect_fix_target(&mut self) -> Result<LiteralAst, DefParseError> {
        let token = self.expect_kind(DefTokenKind::Ident, "a capture name or fix template")?;

        Ok(LiteralAst {
            value: token.span.slice(self.source).to_string(),
            span: token.span,
        })
    }

    fn starts_template_literal(&self) -> bool {
        self.peek()
            .is_some_and(|token| matches!(token.kind, DefTokenKind::String | DefTokenKind::TripleString))
    }

    pub(super) fn expect_template_literal(&mut self, label: &str) -> Result<LiteralAst, DefParseError> {
        if self
            .peek()
            .is_some_and(|token| token.kind == DefTokenKind::TripleString)
        {
            let token = self.expect_kind(DefTokenKind::TripleString, label)?;

            return Ok(LiteralAst {
                value: super::super::dedent::dedent_triple_string(token.span.slice(self.source)),
                span: token.span,
            });
        }

        self.expect_literal(label)
    }

    pub(super) fn parse_optional_tags(&mut self) -> Result<Vec<String>, DefParseError> {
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

    pub(super) fn parse_optional_excludes(&mut self) -> Result<Vec<String>, DefParseError> {
        if !self.peek_is_keyword("excluding") {
            return Ok(Vec::new());
        }

        self.expect_keyword("excluding")?;
        self.parse_string_list("an exclude glob string")
    }
}

fn is_fix_delete_terminator(word: &str) -> bool {
    matches!(
        word,
        "tags" | "preset" | "ignore" | "token" | "pattern" | "fact" | "error" | "warn" | "info"
    )
}
