// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Token-sequence `forbid` rule evaluator and source runner.

use crate::{
    Diagnostic, ForbidRule, IgnoreRules, MatchedStep, ParseReport, RuleMatch, RuleStep, SourceFile, SourcePlan, Span,
    Token, TokenStream, lex_literals_ignoring,
};

/// Evaluates a single [`ForbidRule`] against `stream`, returning one [`Diagnostic`] per match.
pub fn evaluate_forbid(rule: &ForbidRule, file: &SourceFile, stream: &TokenStream) -> Vec<Diagnostic> {
    collect_matches(rule, file, stream)
        .into_iter()
        .map(|matched| Diagnostic {
            rule_id: matched.rule_id,
            severity: matched.severity,
            source: file.id(),
            span: matched.span,
            message: rule.message.clone(),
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

    if active_rules.is_empty() {
        return Vec::new();
    }

    let stream = lex_literals_ignoring(
        file.text(),
        &plan.tokens,
        IgnoreRules {
            comments: &plan.comments,
            strings: &plan.strings,
            interpolations: &plan.interpolations,
        },
    );
    let mut diagnostics = Vec::new();

    for rule in active_rules {
        diagnostics.extend(evaluate_forbid(rule, file, &stream));
    }

    diagnostics.sort_by_key(|diag| diag.span.start);

    diagnostics
}

/// Lexes and evaluates `file`, returning the token stream and detailed rule match trees.
pub fn parse_source(plan: &SourcePlan, file: &SourceFile) -> ParseReport {
    let stream = lex_literals_ignoring(
        file.text(),
        &plan.tokens,
        IgnoreRules {
            comments: &plan.comments,
            strings: &plan.strings,
            interpolations: &plan.interpolations,
        },
    );
    let mut matches = Vec::new();

    for rule in &plan.rules {
        matches.extend(collect_matches(rule, file, &stream));
    }

    matches.sort_by_key(|matched| matched.span.start);

    ParseReport { stream, matches }
}

fn collect_matches(rule: &ForbidRule, file: &SourceFile, stream: &TokenStream) -> Vec<RuleMatch> {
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
        if let Some((end_index, matched_steps)) = match_steps_detailed(tokens, index, steps, file.text()) {
            let span = Span::new(tokens[index].span.start, tokens[end_index - 1].span.end);
            matches.push(RuleMatch {
                rule_id: rule.id,
                severity: rule.severity,
                span,
                steps: matched_steps,
            });

            index = end_index;
            continue;
        }

        index += 1;
    }

    matches
}

fn match_steps_detailed(
    tokens: &[Token],
    start: usize,
    steps: &[RuleStep],
    source: &str,
) -> Option<(usize, Vec<MatchedStep>)> {
    let RuleStep::Token(first_id) = steps[0] else {
        return None;
    };

    if tokens[start].id != first_id {
        return None;
    }

    let mut matched = vec![MatchedStep::Token {
        token_id: first_id,
        span: tokens[start].span,
    }];
    let mut tok_idx = start + 1;
    let mut step_idx = 1;

    while step_idx < steps.len() {
        match steps[step_idx] {
            RuleStep::Token(expected_id) => {
                if tok_idx >= tokens.len() || tokens[tok_idx].id != expected_id {
                    return None;
                }

                // Adjacent token steps may only be separated by whitespace.
                let gap = &source[tokens[tok_idx - 1].span.end as usize..tokens[tok_idx].span.start as usize];

                if !gap.chars().all(char::is_whitespace) {
                    return None;
                }

                matched.push(MatchedStep::Token {
                    token_id: expected_id,
                    span: tokens[tok_idx].span,
                });
                tok_idx += 1;
                step_idx += 1;
            }
            RuleStep::Skip => {
                let RuleStep::Token(anchor_id) = *steps.get(step_idx + 1)? else {
                    return None;
                };

                // Flatly advance to the first matching anchor without inferring delimiter nesting.
                let anchor_idx = (tok_idx..tokens.len()).find(|&idx| tokens[idx].id == anchor_id)?;
                let skip_span = Span::new(tokens[tok_idx - 1].span.end, tokens[anchor_idx].span.start);

                matched.push(MatchedStep::Skipped {
                    token_count: anchor_idx - tok_idx,
                    span: skip_span,
                });
                matched.push(MatchedStep::Token {
                    token_id: anchor_id,
                    span: tokens[anchor_idx].span,
                });
                tok_idx = anchor_idx + 1;
                step_idx += 2;
            }
        }
    }

    Some((tok_idx, matched))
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
            excludes: Vec::new(),
            message: "Remove TODO.".to_string(),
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
