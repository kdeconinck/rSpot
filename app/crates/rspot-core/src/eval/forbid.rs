// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Token-sequence `forbid` rule evaluator and source runner.

use std::collections::BTreeMap;

use crate::{
    Diagnostic, EvalCtx, ForbidRule, IgnoreRules, MatchedStep, ParseReport, RuleMatch, RuleStep, SourceFile,
    SourcePlan, Span, Token, TokenStream, lex_literals_ignoring,
};

/// Evaluates a single [`ForbidRule`] against `stream`, returning one [`Diagnostic`] per match.
pub fn evaluate_forbid(rule: &ForbidRule, file: &SourceFile, stream: &TokenStream) -> Vec<Diagnostic> {
    evaluate_forbid_with_context(rule, &[], IgnoreRules::default(), file, stream)
}

fn evaluate_forbid_with_context(
    rule: &ForbidRule,
    patterns: &[RuleStep],
    ignore: IgnoreRules<'_>,
    file: &SourceFile,
    stream: &TokenStream,
) -> Vec<Diagnostic> {
    collect_matches(rule, patterns, ignore, file, stream)
        .into_iter()
        .map(|matched| Diagnostic {
            rule_id: matched.rule_id,
            severity: matched.severity,
            source: file.id(),
            span: matched.span,
            message: rule.message.render(&matched.captures, file.text()),
            why: rule.why.as_ref().map(|tpl| tpl.render(&matched.captures, file.text())),
        })
        .collect()
}

/// Lexes `file` once into a shared [`TokenStream`] and evaluates all lowered rules in source order.
pub fn evaluate_source(plan: &SourcePlan, file: &SourceFile) -> Vec<Diagnostic> {
    let active_rules: Vec<&ForbidRule> = plan
        .rules
        .iter()
        .filter(|rule| !rule.is_excluded(file.path()))
        .collect();
    let active_fact_rules: Vec<&crate::FactRule> = plan
        .fact_rules
        .iter()
        .filter(|rule| !rule.is_excluded(file.path()))
        .collect();

    if active_rules.is_empty() && active_fact_rules.is_empty() {
        return Vec::new();
    }

    let ignore = IgnoreRules {
        comments: &plan.comments,
        strings: &plan.strings,
        interpolations: &plan.interpolations,
    };
    let stream = lex_literals_ignoring(file.text(), &plan.tokens, ignore);
    let mut diagnostics = Vec::new();

    for rule in active_rules {
        diagnostics.extend(evaluate_forbid_with_context(
            rule,
            &plan.patterns,
            ignore,
            file,
            &stream,
        ));
    }

    if !active_fact_rules.is_empty() {
        let facts = crate::extract_facts(plan, file);

        for rule in active_fact_rules {
            diagnostics.extend(evaluate_fact_rule(rule, &facts, &plan.patterns, ignore, file));
        }
    }

    diagnostics.sort_by_key(|diag| diag.span.start);

    diagnostics
}

fn evaluate_fact_rule(
    rule: &crate::FactRule,
    facts: &[crate::FactInstance],
    patterns: &[RuleStep],
    ignore: IgnoreRules<'_>,
    file: &SourceFile,
) -> Vec<Diagnostic> {
    let empty_caps = BTreeMap::new();
    let mut diagnostics = Vec::new();

    for fact in facts.iter().filter(|fact| fact.fact_name == rule.fact_name) {
        let mut values = BTreeMap::new();

        for meta in ["file.path", "file.dir", "file.name", "file.ext", "line", "span"] {
            if let Some(val) = fact.get(meta) {
                values.insert(format!("{}.{meta}", rule.var), val);
            }
        }

        for (name, val) in &fact.fields {
            values.insert(format!("{}.{name}", rule.var), val.clone());
        }

        if let Some(filter) = &rule.filter
            && !filter.matches_with(EvalCtx {
                captures: &empty_caps,
                values: Some(&values),
                source: file.text(),
                ignore,
                patterns,
            })
        {
            continue;
        }

        diagnostics.push(Diagnostic {
            rule_id: rule.id,
            severity: rule.severity,
            source: file.id(),
            span: fact.span,
            message: rule.message.render_values(&values),
            why: rule.why.as_ref().map(|tpl| tpl.render_values(&values)),
        });
    }

    diagnostics
}

/// Lexes and evaluates `file`, returning the token stream and detailed rule match trees.
pub fn parse_source(plan: &SourcePlan, file: &SourceFile) -> ParseReport {
    let ignore = IgnoreRules {
        comments: &plan.comments,
        strings: &plan.strings,
        interpolations: &plan.interpolations,
    };
    let stream = lex_literals_ignoring(file.text(), &plan.tokens, ignore);
    let mut matches = Vec::new();

    for rule in &plan.rules {
        matches.extend(collect_matches(rule, &plan.patterns, ignore, file, &stream));
    }

    matches.sort_by_key(|matched| matched.span.start);

    ParseReport { stream, matches }
}

fn collect_matches(
    rule: &ForbidRule,
    patterns: &[RuleStep],
    ignore: IgnoreRules<'_>,
    file: &SourceFile,
    stream: &TokenStream,
) -> Vec<RuleMatch> {
    if rule.is_excluded(file.path()) {
        return Vec::new();
    }

    let steps = &rule.steps;
    let tokens = stream.tokens();

    if steps.is_empty() || tokens.is_empty() {
        return Vec::new();
    }

    let mut matches = Vec::new();
    let mut index = 0;

    while index < tokens.len() {
        if let Some(state) = match_from(tokens, patterns, index, steps, file.text())
            && state.tok_idx > index
        {
            let outer_span = Span::new(tokens[index].span.start, tokens[state.tok_idx - 1].span.end);

            if let Some(inner) = &rule.inner_match {
                matches.extend(collect_inner_matches(
                    rule,
                    inner,
                    &state,
                    outer_span,
                    patterns,
                    ignore,
                    file.text(),
                ));
                index = state.tok_idx;
                continue;
            }

            if let Some(filter) = &rule.filter
                && !filter.matches_with(EvalCtx {
                    captures: &state.captures,
                    values: None,
                    source: file.text(),
                    ignore,
                    patterns,
                })
            {
                index += 1;
                continue;
            }

            matches.push(RuleMatch {
                rule_id: rule.id,
                severity: rule.severity,
                span: outer_span,
                steps: state.matched,
                captures: state.captures,
            });

            index = state.tok_idx;
            continue;
        }

        index += 1;
    }

    matches
}

fn collect_inner_matches(
    rule: &ForbidRule,
    inner: &crate::InnerMatch,
    outer_state: &MatchState,
    outer_span: Span,
    patterns: &[RuleStep],
    ignore: IgnoreRules<'_>,
    source: &str,
) -> Vec<RuleMatch> {
    let scope_span = find_inner_scope_span(&outer_state.matched, outer_span, source);
    let inner_text = scope_span.slice(source);
    let inner_stream = lex_literals_ignoring(inner_text, &inner.tokens, ignore);
    let inner_tokens = inner_stream.tokens();
    let mut results = Vec::new();
    let mut idx = 0;

    while idx < inner_tokens.len() {
        if let Some(inner_state) = match_from(inner_tokens, patterns, idx, &inner.steps, inner_text)
            && inner_state.tok_idx > idx
        {
            let offset = scope_span.start;
            let mut merged_captures = outer_state.captures.clone();

            for (name, cap_span) in inner_state.captures {
                merged_captures.insert(name, Span::new(offset + cap_span.start, offset + cap_span.end));
            }

            if let Some(filter) = &rule.filter
                && !filter.matches_with(EvalCtx {
                    captures: &merged_captures,
                    values: None,
                    source,
                    ignore,
                    patterns,
                })
            {
                idx += 1;
                continue;
            }

            let match_span = Span::new(
                offset + inner_tokens[idx].span.start,
                offset + inner_tokens[inner_state.tok_idx - 1].span.end,
            );
            let shifted_steps = inner_state
                .matched
                .into_iter()
                .map(|step| shift_matched_step(step, offset))
                .collect();

            results.push(RuleMatch {
                rule_id: rule.id,
                severity: rule.severity,
                span: match_span,
                steps: shifted_steps,
                captures: merged_captures,
            });

            idx = inner_state.tok_idx;
            continue;
        }

        idx += 1;
    }

    results
}

fn find_inner_scope_span(steps: &[MatchedStep], fallback: Span, source: &str) -> Span {
    for step in steps.iter().rev() {
        if let MatchedStep::Token { span, .. } = *step {
            let text = span.slice(source);
            let mut chars = text.chars();

            if let (Some(first), Some(last)) = (chars.next(), chars.next_back())
                && matches!((first, last), ('(', ')') | ('{', '}') | ('[', ']'))
            {
                let start = span.start + u32::try_from(first.len_utf8()).expect("delimiter fits in u32");
                let end = span.end - u32::try_from(last.len_utf8()).expect("delimiter fits in u32");

                return Span::new(start, end);
            }
        }
    }

    fallback
}

fn shift_matched_step(step: MatchedStep, offset: u32) -> MatchedStep {
    match step {
        MatchedStep::Token { token_id, span } => MatchedStep::Token {
            token_id,
            span: Span::new(offset + span.start, offset + span.end),
        },
        MatchedStep::Skipped { token_count, span } => MatchedStep::Skipped {
            token_count,
            span: Span::new(offset + span.start, offset + span.end),
        },
    }
}

#[derive(Clone)]
pub(crate) struct MatchState {
    pub(crate) tok_idx: usize,
    require_ws: bool,
    matched: Vec<MatchedStep>,
    pub(crate) captures: BTreeMap<String, Span>,
    active_patterns: Vec<(usize, usize)>,
}

#[derive(Clone, Copy)]
enum Cont<'a> {
    Step(&'a RuleStep),
    Repeat { inner: &'a RuleStep, min_tok: usize },
    ExitPattern,
    ExitCapture { name: &'a str, start_tok: usize },
}

pub(crate) fn match_from(
    tokens: &[Token],
    patterns: &[RuleStep],
    start: usize,
    steps: &[RuleStep],
    source: &str,
) -> Option<MatchState> {
    let cont: Vec<Cont<'_>> = steps.iter().map(Cont::Step).collect();
    let state = MatchState {
        tok_idx: start,
        require_ws: false,
        matched: Vec::new(),
        captures: BTreeMap::new(),
        active_patterns: Vec::new(),
    };

    match_cont(tokens, patterns, source, &cont, state)
}

fn match_cont(
    tokens: &[Token],
    patterns: &[RuleStep],
    source: &str,
    cont: &[Cont<'_>],
    mut state: MatchState,
) -> Option<MatchState> {
    let Some((&first, rest)) = cont.split_first() else {
        return Some(state);
    };

    match first {
        Cont::Step(RuleStep::Token(expected_id)) => {
            if state.tok_idx >= tokens.len() || tokens[state.tok_idx].id != *expected_id {
                return None;
            }

            // Adjacent token steps may only be separated by whitespace.
            if state.require_ws {
                let prev_end = tokens[state.tok_idx - 1].span.end as usize;
                let next_start = tokens[state.tok_idx].span.start as usize;

                if !source[prev_end..next_start].chars().all(char::is_whitespace) {
                    return None;
                }
            }

            state.matched.push(MatchedStep::Token {
                token_id: *expected_id,
                span: tokens[state.tok_idx].span,
            });
            state.tok_idx += 1;
            state.require_ws = true;

            match_cont(tokens, patterns, source, rest, state)
        }
        Cont::Step(RuleStep::Skip) => {
            let Some((&Cont::Step(RuleStep::Token(anchor_id)), after_anchor)) = rest.split_first() else {
                return None;
            };

            // Flatly advance to the first matching anchor without inferring delimiter nesting.
            let anchor_idx = (state.tok_idx..tokens.len()).find(|&idx| tokens[idx].id == *anchor_id)?;
            let skip_start = if state.tok_idx > 0 {
                tokens[state.tok_idx - 1].span.end
            } else {
                tokens[anchor_idx].span.start
            };
            let skip_span = Span::new(skip_start, tokens[anchor_idx].span.start);

            state.matched.push(MatchedStep::Skipped {
                token_count: anchor_idx - state.tok_idx,
                span: skip_span,
            });
            state.matched.push(MatchedStep::Token {
                token_id: *anchor_id,
                span: tokens[anchor_idx].span,
            });
            state.tok_idx = anchor_idx + 1;
            state.require_ws = true;

            match_cont(tokens, patterns, source, after_anchor, state)
        }
        Cont::Step(RuleStep::Seq(items)) => {
            let mut next = Vec::with_capacity(items.len() + rest.len());
            next.extend(items.iter().map(Cont::Step));
            next.extend_from_slice(rest);

            match_cont(tokens, patterns, source, &next, state)
        }
        Cont::Step(RuleStep::Alt(branches)) => {
            let mut next = Vec::with_capacity(rest.len() + 1);

            for branch in branches {
                next.clear();
                next.push(Cont::Step(branch));
                next.extend_from_slice(rest);

                if let Some(found) = match_cont(tokens, patterns, source, &next, state.clone()) {
                    return Some(found);
                }
            }

            None
        }
        Cont::Step(RuleStep::Optional(inner)) => {
            let mut next = Vec::with_capacity(rest.len() + 1);
            next.push(Cont::Step(inner));
            next.extend_from_slice(rest);

            if let Some(found) = match_cont(tokens, patterns, source, &next, state.clone()) {
                return Some(found);
            }

            match_cont(tokens, patterns, source, rest, state)
        }
        Cont::Step(RuleStep::ZeroOrMore(inner)) => {
            let mut next = Vec::with_capacity(rest.len() + 2);
            next.push(Cont::Step(inner));
            next.push(Cont::Repeat {
                inner,
                min_tok: state.tok_idx + 1,
            });
            next.extend_from_slice(rest);

            if let Some(found) = match_cont(tokens, patterns, source, &next, state.clone()) {
                return Some(found);
            }

            match_cont(tokens, patterns, source, rest, state)
        }
        Cont::Step(RuleStep::OneOrMore(inner)) => {
            let mut next = Vec::with_capacity(rest.len() + 2);
            next.push(Cont::Step(inner));
            next.push(Cont::Repeat {
                inner,
                min_tok: state.tok_idx + 1,
            });
            next.extend_from_slice(rest);

            match_cont(tokens, patterns, source, &next, state)
        }
        Cont::Step(RuleStep::Pattern(pattern_id)) => {
            let key = (*pattern_id, state.tok_idx);

            // Cut unguarded left-recursive cycles at the same token position.
            if state.active_patterns.contains(&key) {
                return None;
            }

            let body = patterns.get(*pattern_id)?;
            state.active_patterns.push(key);

            let mut next = Vec::with_capacity(rest.len() + 2);
            next.push(Cont::Step(body));
            next.push(Cont::ExitPattern);
            next.extend_from_slice(rest);

            match_cont(tokens, patterns, source, &next, state)
        }
        Cont::Repeat { inner, min_tok } => {
            if state.tok_idx >= min_tok {
                let mut next = Vec::with_capacity(rest.len() + 2);
                next.push(Cont::Step(inner));
                next.push(Cont::Repeat {
                    inner,
                    min_tok: state.tok_idx + 1,
                });
                next.extend_from_slice(rest);

                if let Some(found) = match_cont(tokens, patterns, source, &next, state.clone()) {
                    return Some(found);
                }
            }

            match_cont(tokens, patterns, source, rest, state)
        }
        Cont::Step(RuleStep::Capture { name, inner }) => {
            let mut next = Vec::with_capacity(rest.len() + 2);
            next.push(Cont::Step(inner));
            next.push(Cont::ExitCapture {
                name,
                start_tok: state.tok_idx,
            });
            next.extend_from_slice(rest);

            match_cont(tokens, patterns, source, &next, state)
        }
        Cont::ExitCapture { name, start_tok } => {
            let span = if state.tok_idx > start_tok {
                Span::new(tokens[start_tok].span.start, tokens[state.tok_idx - 1].span.end)
            } else {
                let offset = tokens.get(start_tok).map_or(source.len() as u32, |tok| tok.span.start);
                Span::new(offset, offset)
            };

            state.captures.insert(name.to_string(), span);

            match_cont(tokens, patterns, source, rest, state)
        }
        Cont::ExitPattern => {
            let _ = state.active_patterns.pop();

            match_cont(tokens, patterns, source, rest, state)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{evaluate_forbid, evaluate_source};
    use crate::{
        ForbidRule, Interner, LineCol, RuleStep, Severity, SourceTable, Span, Token, TokenId, TokenStream, lex_literal,
        lower_source, parse_definition,
    };

    fn make_rule(token_ids: Vec<TokenId>) -> ForbidRule {
        let mut interner = Interner::new();
        let id = interner.intern("NO_TODO");

        ForbidRule {
            id,
            severity: Severity::Warn,
            steps: token_ids.into_iter().map(RuleStep::Token).collect(),
            inner_match: None,
            captures: Vec::new(),
            filter: None,
            excludes: Vec::new(),
            message: crate::MessageTemplate::literal("Remove TODO."),
            why: None,
        }
    }

    fn plan_for(definition: &str) -> crate::SourcePlan {
        let ast = parse_definition(definition).unwrap();
        let mut interner = Interner::new();

        lower_source(&ast, &mut interner).unwrap()
    }

    #[test]
    fn evaluate_forbid_no_matching_tokens_returns_empty() {
        // Arrange.
        let rule = make_rule(vec![TokenId(0)]);
        let mut sources = SourceTable::new();
        let id = sources.add("a.txt", "x");
        let mut stream = TokenStream::new();
        stream.push_token(Token::new(TokenId(1), Span::new(0, 1)));

        // Act.
        let diagnostics = evaluate_forbid(&rule, sources.get(id), &stream);

        // Assert.
        assert!(diagnostics.is_empty());
    }

    #[test]
    fn evaluate_forbid_multiple_hits_returns_all_diagnostics() {
        // Arrange.
        let rule = make_rule(vec![TokenId(0)]);
        let mut sources = SourceTable::new();
        let id = sources.add("a.txt", "TODO ok TODO");
        let stream = lex_literal("TODO ok TODO", TokenId(0), "TODO");

        // Act.
        let diagnostics = evaluate_forbid(&rule, sources.get(id), &stream);

        // Assert.
        let spans: Vec<Span> = diagnostics.iter().map(|diag| diag.span).collect();

        assert_eq!(spans, vec![Span::new(0, 4), Span::new(8, 12)]);
    }

    #[test]
    fn evaluate_source_multiline_file_reports_exact_line_and_column() {
        // Arrange.
        let plan = plan_for(r#"source txt from "*.txt" { warn NO_TODO forbid "TODO" message "Remove TODO." }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("notes.txt", "line 1\n  TODO");
        let file = sources.get(id);

        // Act.
        let diagnostics = evaluate_source(&plan, file);

        // Assert.
        let pos = file.position(diagnostics[0].span.start);

        assert_eq!(pos, LineCol { line: 2, column: 3 });
    }

    #[test]
    fn evaluate_source_multiple_rules_orders_diagnostics_by_position() {
        // Arrange.
        let plan = plan_for(
            r#"
source txt from "*.txt" {
  warn NO_TODO  forbid "TODO"  message "Remove TODO."
  error NO_FIXME forbid "FIXME" message "Remove FIXME."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("notes.txt", "FIXME then TODO");
        let file = sources.get(id);

        // Act.
        let diagnostics = evaluate_source(&plan, file);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["Remove FIXME.", "Remove TODO."]);
    }

    #[test]
    fn evaluate_source_overlapping_literals_uses_longest_match() {
        // Arrange.
        let plan = plan_for(
            r#"
source txt from "*.txt" {
  warn SINGLE forbid "="  message "single"
  warn DOUBLE forbid "==" message "double"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("expr.txt", "a == b");
        let file = sources.get(id);

        // Act.
        let diagnostics = evaluate_source(&plan, file);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["double"]);
    }

    #[test]
    fn evaluate_source_exact_sequence_spans_first_to_last_token() {
        // Arrange.
        let plan = plan_for(r#"source js from "*.js" { warn NO_LOG forbid "console" "." "log" message "Avoid." }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("app.js", "console.log('hi')");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        assert_eq!(diagnostics[0].span, Span::new(0, 11));
    }

    #[test]
    fn evaluate_source_sequence_with_intervening_whitespace_matches() {
        // Arrange.
        let plan = plan_for(r#"source js from "*.js" { warn NO_LOG forbid "console" "." "log" message "Avoid." }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("app.js", "console  .\n  log('hi')");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        assert_eq!(diagnostics[0].span, Span::new(0, 16));
    }

    #[test]
    fn evaluate_source_sequence_with_non_whitespace_gap_does_not_match() {
        // Arrange.
        let plan = plan_for(r#"source js from "*.js" { warn NO_LOG forbid "console" "." "log" message "Avoid." }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("app.js", "console foo.log('hi')");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        assert!(diagnostics.is_empty());
    }

    #[test]
    fn evaluate_source_partial_sequence_does_not_match() {
        // Arrange.
        let plan = plan_for(r#"source js from "*.js" { warn NO_LOG forbid "console" "." "log" message "Avoid." }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("app.js", "console.info('hi')");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        assert!(diagnostics.is_empty());
    }

    #[test]
    fn evaluate_source_rule_excluding_skips_only_matching_rule() {
        // Arrange.
        let plan = plan_for(
            r#"
source txt from "**/*.txt" {
  warn NO_TODO  forbid "TODO"  excluding "**/generated/**" message "todo"
  error NO_FIXME forbid "FIXME" message "fixme"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("src/generated/notes.txt", "TODO FIXME");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["fixme"]);
    }

    #[test]
    fn evaluate_source_ignore_comments_skips_matches_inside_comments() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  ignore comments "//", "/*".."*/"
  warn NO_TODO forbid "TODO" message "Remove TODO."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("app.cs", "// TODO\n/* TODO */\nTODO");
        let file = sources.get(id);

        // Act.
        let diagnostics = evaluate_source(&plan, file);

        // Assert.
        let pos = file.position(diagnostics[0].span.start);

        assert_eq!((diagnostics.len(), pos), (1, LineCol { line: 3, column: 1 }));
    }

    #[test]
    fn evaluate_source_ignore_strings_skips_matches_inside_literals() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  ignore strings "\"", "@\"".."\""
  warn NO_TODO forbid "TODO" message "Remove TODO."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("app.cs", "var a = \"TODO\";\nvar b = @\"TODO\";\nTODO");
        let file = sources.get(id);

        // Act.
        let diagnostics = evaluate_source(&plan, file);

        // Assert.
        let pos = file.position(diagnostics[0].span.start);

        assert_eq!((diagnostics.len(), pos), (1, LineCol { line: 3, column: 1 }));
    }

    #[test]
    fn evaluate_source_ignore_strings_except_analyzes_interpolation_expr() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  ignore strings "\"" except "$\"".."{"
  warn NO_DATETIME_NOW forbid "DateTime" "." "Now" message "Use UtcNow."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("app.cs", "var a = \"DateTime.Now\";\nvar b = $\"{DateTime.Now}\";");
        let file = sources.get(id);

        // Act.
        let diagnostics = evaluate_source(&plan, file);

        // Assert.
        let pos = file.position(diagnostics[0].span.start);

        assert_eq!((diagnostics.len(), pos), (1, LineCol { line: 2, column: 12 }));
    }

    #[test]
    fn evaluate_source_flat_skip_allows_trailing_comma_and_mixed_punctuation() {
        // Arrange.
        let plan = plan_for(r#"source x from "*.x" { warn R forbid "fn" "(" ... ")" message "call" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "fn(a; b: [1, 2],)");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        assert_eq!(diagnostics[0].span, Span::new(0, 17));
    }

    #[test]
    fn evaluate_source_flat_skip_stops_at_first_anchor_without_nesting() {
        // Arrange.
        let plan = plan_for(r#"source x from "*.x" { warn R forbid "(" ... ")" message "group" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "(a, (b))");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        assert_eq!(diagnostics[0].span, Span::new(0, 7));
    }

    #[test]
    fn evaluate_source_flat_skip_matches_empty_span_between_anchors() {
        // Arrange.
        let plan = plan_for(r#"source x from "*.x" { warn R forbid "(" ... ")" message "group" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "call()");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        assert_eq!(diagnostics[0].span, Span::new(4, 6));
    }

    #[test]
    fn evaluate_source_flat_skip_ignores_anchor_inside_string() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  ignore strings "\""
  warn R forbid "(" ... ")" message "group"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "f(\")\", x)");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        assert_eq!(diagnostics[0].span, Span::new(1, 9));
    }

    #[test]
    fn evaluate_source_alternation_matches_second_branch_on_backtrack() {
        // Arrange.
        let plan = plan_for(r#"source x from "*.x" { warn R forbid ("a" | "a" "b") "c" message "m" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "a b c");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        assert_eq!(diagnostics[0].span, Span::new(0, 5));
    }

    #[test]
    fn evaluate_source_optional_matches_when_present_and_absent() {
        // Arrange.
        let plan = plan_for(r#"source x from "*.x" { warn R forbid "async"? "fn" message "m" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "async fn; fn");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        let spans: Vec<Span> = diagnostics.iter().map(|diag| diag.span).collect();

        assert_eq!(spans, vec![Span::new(0, 8), Span::new(10, 12)]);
    }

    #[test]
    fn evaluate_source_zero_or_more_matches_repeated_dotted_segments() {
        // Arrange.
        let plan = plan_for(r#"source x from "*.x" { warn R forbid ident ("." ident)* message "m" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "a.b.c");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        assert_eq!(diagnostics[0].span, Span::new(0, 5));
    }

    #[test]
    fn evaluate_source_one_or_more_backtracks_for_trailing_anchor() {
        // Arrange.
        let plan = plan_for(r#"source x from "*.x" { warn R forbid "a"+ "a" message "m" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "a a a");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        assert_eq!(diagnostics[0].span, Span::new(0, 5));
    }

    #[test]
    fn evaluate_source_one_or_more_zero_progress_inner_terminates() {
        // Arrange.
        let plan = plan_for(r#"source x from "*.x" { warn R forbid ("a"?)+ "b" message "m" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "b");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        assert_eq!(diagnostics[0].span, Span::new(0, 1));
    }

    #[test]
    fn evaluate_source_reused_pattern_matches_in_two_rules() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  pattern qual = ident ("." ident)*
  warn FIRST  forbid "call" qual message "first"
  error SECOND forbid "drop" qual message "second"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "call a.b; drop c.d");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["first", "second"]);
    }

    #[test]
    fn evaluate_source_recursive_balanced_pattern_matches_nested_parens() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  pattern group = "(" group* ")"
  warn R forbid group message "group"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "( ( ) ( ) )");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        assert_eq!(diagnostics[0].span, Span::new(0, 11));
    }

    #[test]
    fn evaluate_source_left_recursive_pattern_terminates_safely() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  pattern a = b
  pattern b = a
  warn R forbid a message "loop"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "x");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        assert!(diagnostics.is_empty());
    }

    #[test]
    fn evaluate_source_for_each_rule_filters_and_interpolates_fact_fields() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  ignore comments "//"
  ignore strings "\""
  fact Route match verb:("MapGet" | "MapPost") "(" route:str ")" chain:("." ident "(" str ")")* {
    clean_route = route.unquote()
    has_tag = chain contains ".tag("
  }

  warn ROUTE_MISSING_TAG
    for each r in Route
    where !r.has_tag
    message "Route '{r.clean_route}' in '{r.file.name}' is missing a tag."
    why "Add .tag(...) to {r.verb}."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("api/Routes.cs", "MapGet(\"/ok\").tag(\"Ok\"); MapPost(\"/missing\")");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        assert_eq!(
            (
                diagnostics.len(),
                diagnostics[0].message.as_str(),
                diagnostics[0].why.as_deref()
            ),
            (
                1,
                "Route '/missing' in 'Routes.cs' is missing a tag.",
                Some("Add .tag(...) to MapPost.")
            )
        );
    }

    #[test]
    fn evaluate_source_nested_match_reports_inner_span_line_and_column() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  ignore comments "//"
  ignore strings "\""
  warn EMPTY_REASON
    forbid "SuppressMessage" parens
    match ("reason" "=" text:str)
    where text.unquote().trim() == ""
    message "Empty reason."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.cs", "SuppressMessage(\n  \"Rule\",\n  reason = \"   \"\n)");
        let file = sources.get(id);

        // Act.
        let diagnostics = evaluate_source(&plan, file);

        // Assert.
        let pos = file.position(diagnostics[0].span.start);

        assert_eq!(
            (diagnostics.len(), pos, diagnostics[0].span.slice(file.text())),
            (1, LineCol { line: 3, column: 3 }, "reason = \"   \"")
        );
    }

    #[test]
    fn evaluate_source_nested_match_reports_multiple_inner_hits() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  ignore strings "\""
  warn EMPTY_OPTION
    forbid "options" braces
    match (key:ident "=" val:str)
    where val.unquote().trim() == ""
    message "Empty '{key}'."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "options { first = \"\"; ok = \"yes\"; second = \"   \"; }");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["Empty 'first'.", "Empty 'second'."]);
    }

    #[test]
    fn evaluate_source_does_not_contain_reports_when_subpattern_absent() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  ignore comments "//"
  ignore strings "\""
  warn R
    forbid "SuppressMessage" args:parens
    where args does not contain ("reason" "=" str)
    message "Missing reason."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.cs", r#"SuppressMessage("A", "B")"#);

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn evaluate_source_does_not_contain_ignores_when_subpattern_present() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  ignore strings "\""
  warn R
    forbid "SuppressMessage" args:parens
    where args does not contain ("reason" "=" str)
    message "Missing reason."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.cs", r#"SuppressMessage("A", reason = "Needed.")"#);

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        assert!(diagnostics.is_empty());
    }

    #[test]
    fn evaluate_source_contains_finds_nested_subpattern_and_ignores_comments() {
        // Arrange.
        let plan = plan_for(
            r#"
source cs from "**/*.cs" {
  ignore comments "//"
  ignore strings "\""
  warn R
    forbid "Call" args:parens
    where args contains ("flag" "=" str)
    message "Found flag."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.cs", "Call(// flag = \"no\"\n1)\nCall(inner(flag = \"yes\"))");
        let file = sources.get(id);

        // Act.
        let diagnostics = evaluate_source(&plan, file);

        // Assert.
        let pos = file.position(diagnostics[0].span.start);

        assert_eq!((diagnostics.len(), pos), (1, LineCol { line: 3, column: 1 }));
    }

    #[test]
    fn evaluate_source_where_unquote_trim_and_lower_filter_quoted_strings() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid s:str
    where s.unquote().trim().lower() == "empty"
    message "Got '{s.unquote().trim().lower()}'."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", r#""  EmPtY  " "other" """#);

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["Got 'empty'."]);
    }

    #[test]
    fn evaluate_source_where_starts_with_and_ends_with_match_prefixes_and_suffixes() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid name:ident
    where name.startsWith("tests_") && name.endsWith("_ok")
    message "{name}"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "tests_foo_ok test_foo_ok tests_foo_bad");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["tests_foo_ok"]);
    }

    #[test]
    fn evaluate_source_where_unquote_leaves_empty_string_intact() {
        // Arrange.
        let plan = plan_for(r#"source x from "*.x" { warn R forbid s:str where s.unquote() == "" message "empty" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", r#""" "a""#);

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn evaluate_source_where_comparison_filters_matches() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid "port" "=" p:int
    where p > 1024 && p <= 65535
    message "High port {p}."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "port = 80; port = 8080; port = 70000");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["High port 8080."]);
    }

    #[test]
    fn evaluate_source_where_not_operator_negates_comparison() {
        // Arrange.
        let plan =
            plan_for(r#"source x from "*.x" { warn R forbid name:ident where !(name == "ok") message "{name}" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "ok bad");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["bad"]);
    }

    #[test]
    fn evaluate_source_where_and_short_circuits_invalid_rhs() {
        // Arrange.
        let plan = plan_for(r#"source x from "*.x" { warn R forbid name:ident where false && name > 5 message "m" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "abc");
        let file = sources.get(id);
        let report = super::parse_source(
            &plan_for(r#"source x from "*.x" { warn R forbid name:ident message "m" }"#),
            file,
        );

        // Act.
        let value = plan.rules[0]
            .filter
            .as_ref()
            .unwrap()
            .eval(&report.matches[0].captures, file.text());

        // Assert.
        assert_eq!(value, Ok(crate::Value::Bool(false)));
    }

    #[test]
    fn evaluate_source_where_or_short_circuits_invalid_rhs() {
        // Arrange.
        let plan = plan_for(r#"source x from "*.x" { warn R forbid name:ident where true || name > 5 message "m" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "abc");
        let file = sources.get(id);
        let report = super::parse_source(
            &plan_for(r#"source x from "*.x" { warn R forbid name:ident message "m" }"#),
            file,
        );

        // Act.
        let value = plan.rules[0]
            .filter
            .as_ref()
            .unwrap()
            .eval(&report.matches[0].captures, file.text());

        // Assert.
        assert_eq!(value, Ok(crate::Value::Bool(true)));
    }

    #[test]
    fn evaluate_source_interpolates_message_and_why_with_escapes_and_brackets() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  warn R
    forbid target:ident "(" ... ")"
    message "Avoid '{target}' [deprecated] {{literal}}."
    why "Replace '{target}'."
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "alert(1)");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        assert_eq!(
            (diagnostics[0].message.as_str(), diagnostics[0].why.as_deref()),
            ("Avoid 'alert' [deprecated] {literal}.", Some("Replace 'alert'."))
        );
    }

    #[test]
    fn parse_source_named_capture_records_matched_span() {
        // Arrange.
        let plan = plan_for(
            r#"
source x from "*.x" {
  pattern qual = ident ("." ident)*
  warn R forbid target:qual "(" ... ")" message "m"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "console.log(1)");
        let file = sources.get(id);

        // Act.
        let report = super::parse_source(&plan, file);

        // Assert.
        let captured = report.matches[0].captures["target"].slice(file.text());

        assert_eq!(captured, "console.log");
    }

    #[test]
    fn parse_source_alternation_capture_binds_winning_branch() {
        // Arrange.
        let plan = plan_for(r#"source x from "*.x" { warn R forbid (verb:"get" | verb:"post") message "m" }"#);
        let mut sources = SourceTable::new();
        let id = sources.add("a.x", "post");
        let file = sources.get(id);

        // Act.
        let report = super::parse_source(&plan, file);

        // Assert.
        let captured = report.matches[0].captures["verb"].slice(file.text());

        assert_eq!(captured, "post");
    }

    #[test]
    fn evaluate_source_rule_excluding_still_reports_on_non_excluded_file() {
        // Arrange.
        let plan = plan_for(
            r#"
source txt from "**/*.txt" {
  warn NO_TODO forbid "TODO" excluding "**/generated/**" message "todo"
}
"#,
        );
        let mut sources = SourceTable::new();
        let id = sources.add("src/notes.txt", "TODO");

        // Act.
        let diagnostics = evaluate_source(&plan, sources.get(id));

        // Assert.
        assert_eq!(diagnostics.len(), 1);
    }
}
