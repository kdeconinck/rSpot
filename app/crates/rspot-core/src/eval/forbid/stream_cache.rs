// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Per-rule isolated token stream cache.
use std::collections::{BTreeMap, BTreeSet};

use crate::{
    IgnoreRules, RuleStep, SourceFile, SourcePlan, TokenDef, TokenId, TokenPattern, TokenStream, lex_literals_ignoring,
};

/// Lazily lexes and caches token streams for one file keyed by active isolated-token sets.
pub(crate) struct StreamCache<'a> {
    plan: &'a SourcePlan,
    file: &'a SourceFile,
    ignore: IgnoreRules<'a>,
    isolated_ids: Vec<TokenId>,
    streams: BTreeMap<Vec<TokenId>, TokenStream>,
}

impl<'a> StreamCache<'a> {
    pub(crate) fn new(plan: &'a SourcePlan, file: &'a SourceFile, ignore: IgnoreRules<'a>) -> Self {
        let isolated_ids = plan
            .tokens
            .iter()
            .filter(|def| is_isolated_token(&def.pattern))
            .map(|def| def.id)
            .collect();

        Self {
            plan,
            file,
            ignore,
            isolated_ids,
            streams: BTreeMap::new(),
        }
    }

    pub(crate) fn get_for_steps(&mut self, steps: &[RuleStep]) -> &TokenStream {
        let key = if self.isolated_ids.is_empty() {
            Vec::new()
        } else {
            let mut referenced = BTreeSet::new();
            let mut visited_patterns = BTreeSet::new();

            let mut collector = IsolatedTokenCollector {
                token_defs: &self.plan.tokens,
                patterns: &self.plan.patterns,
                visited_patterns: &mut visited_patterns,
                out: &mut referenced,
            };

            for step in steps {
                collector.collect(step);
            }

            referenced.into_iter().collect()
        };

        self.get_or_lex(key)
    }

    pub(crate) fn full_stream(&mut self) -> &TokenStream {
        let key = self.isolated_ids.clone();

        self.get_or_lex(key)
    }

    fn get_or_lex(&mut self, key: Vec<TokenId>) -> &TokenStream {
        if self.streams.contains_key(&key) {
            return self.streams.get(&key).expect("stream was just verified");
        }

        let stream = if key.len() == self.isolated_ids.len() {
            lex_literals_ignoring(self.file.text(), &self.plan.tokens, self.ignore)
        } else {
            let filtered: Vec<TokenDef> = self
                .plan
                .tokens
                .iter()
                .filter(|def| !is_isolated_token(&def.pattern) || key.contains(&def.id))
                .cloned()
                .collect();

            lex_literals_ignoring(self.file.text(), &filtered, self.ignore)
        };

        self.streams.entry(key).or_insert(stream)
    }
}

/// Token classes that can hide or split another rule's matches when emitted globally.
fn is_isolated_token(pattern: &TokenPattern) -> bool {
    matches!(
        pattern,
        TokenPattern::Custom(_) | TokenPattern::Newline | TokenPattern::Str | TokenPattern::DocComment
    )
}

struct IsolatedTokenCollector<'a> {
    token_defs: &'a [TokenDef],
    patterns: &'a [RuleStep],
    visited_patterns: &'a mut BTreeSet<usize>,
    out: &'a mut BTreeSet<TokenId>,
}

impl IsolatedTokenCollector<'_> {
    fn collect(&mut self, step: &RuleStep) {
        match step {
            RuleStep::Token(id) => record_isolated_token(*id, self.token_defs, self.out),
            RuleStep::Delim { .. } | RuleStep::Skip => {}
            RuleStep::Seq(items) | RuleStep::Alt(items) => {
                for item in items {
                    self.collect(item);
                }
            }
            RuleStep::Optional(inner)
            | RuleStep::ZeroOrMore(inner)
            | RuleStep::OneOrMore(inner)
            | RuleStep::Capture { inner, .. }
            | RuleStep::Lookahead { inner, .. }
            | RuleStep::Lookbehind { inner, .. } => {
                self.collect(inner);
            }
            RuleStep::Pattern(idx) => {
                if self.visited_patterns.insert(*idx)
                    && let Some(body) = self.patterns.get(*idx)
                {
                    self.collect(body);
                }
            }
        }
    }
}

fn record_isolated_token(id: TokenId, token_defs: &[TokenDef], out: &mut BTreeSet<TokenId>) {
    if token_defs
        .iter()
        .any(|def| def.id == id && is_isolated_token(&def.pattern))
    {
        out.insert(id);
    }
}
