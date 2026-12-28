// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Token-sequence `forbid` rule evaluator and source runner.

use crate::{
    Diagnostic, ForbidRule, IgnoreRules, SourceFile, SourcePlan, Span, Token, TokenStream, lex_literals_ignoring,
};

/// Evaluates a single [`ForbidRule`] against `stream`, returning one [`Diagnostic`] per match.
pub fn evaluate_forbid(rule: &ForbidRule, file: &SourceFile, stream: &TokenStream) -> Vec<Diagnostic> {
    if rule.is_excluded(file.path()) {
        return Vec::new();
    }

    let pattern = &rule.token_ids;
    let tokens = stream.tokens();

    if pattern.is_empty() || tokens.len() < pattern.len() {
        return Vec::new();
    }

    let mut diagnostics = Vec::new();
    let mut index = 0;

    while index + pattern.len() <= tokens.len() {
        let slice = &tokens[index..index + pattern.len()];

        if matches_sequence(slice, pattern, file.text()) {
            let span = Span::new(slice[0].span.start, slice[slice.len() - 1].span.end);
            diagnostics.push(Diagnostic {
                rule_id: rule.id,
                severity: rule.severity,
                source: file.id(),
                span,
                message: rule.message.clone(),
            });

            index += pattern.len();

            continue;
        }

        index += 1;
    }

    diagnostics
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

// Adjacent sequence tokens may only be separated by whitespace.
fn matches_sequence(tokens: &[Token], pattern: &[crate::TokenId], source: &str) -> bool {
    for (token, &expected_id) in tokens.iter().zip(pattern.iter()) {
        if token.id != expected_id {
            return false;
        }
    }

    for pair in tokens.windows(2) {
        let gap = &source[pair[0].span.end as usize..pair[1].span.start as usize];

        if !gap.chars().all(char::is_whitespace) {
            return false;
        }
    }

    true
}

#[cfg(test)]
mod tests {
    use super::{evaluate_forbid, evaluate_source};
    use crate::{
        ForbidRule, Interner, LineCol, Severity, SourceTable, Span, Token, TokenId, TokenStream, lex_literal,
        lower_source, parse_definition,
    };

    fn make_rule(token_ids: Vec<TokenId>) -> ForbidRule {
        let mut interner = Interner::new();
        let id = interner.intern("NO_TODO");

        ForbidRule {
            id,
            severity: Severity::Warn,
            token_ids,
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
