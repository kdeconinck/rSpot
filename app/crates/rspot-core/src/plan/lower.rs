// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowers a parsed [`SourceAst`] into an interned [`SourcePlan`].
use super::{CommentSpec, ForbidRule, LowerError, SourcePlan, TokenDef};
use crate::{CommentSpecAst, Interner, SourceAst, TokenId};

/// Lowers `ast` into a [`SourcePlan`], interning identifiers into `interner`.
pub fn lower_source(ast: &SourceAst, interner: &mut Interner) -> Result<SourcePlan, LowerError> {
    let name = interner.intern(&ast.name);
    let comments = lower_comments(&ast.comments)?;
    let mut tokens: Vec<TokenDef> = Vec::new();
    let mut rules: Vec<ForbidRule> = Vec::with_capacity(ast.rules.len());

    for rule in &ast.rules {
        let mut token_ids = Vec::with_capacity(rule.literals.len());

        for literal in &rule.literals {
            if literal.value.is_empty() {
                return Err(LowerError::new("forbidden literal must not be empty", literal.span));
            }

            token_ids.push(intern_token(&mut tokens, &literal.value));
        }

        let id = interner.intern(&rule.id);

        rules.push(ForbidRule {
            id,
            severity: rule.severity,
            token_ids,
            excludes: rule.excludes.clone(),
            message: rule.message.clone(),
        });
    }

    Ok(SourcePlan {
        name,
        includes: ast.includes.clone(),
        excludes: ast.excludes.clone(),
        comments,
        tokens,
        rules,
    })
}

fn lower_comments(specs: &[CommentSpecAst]) -> Result<Vec<CommentSpec>, LowerError> {
    let mut lowered = Vec::with_capacity(specs.len());

    for spec in specs {
        match spec {
            CommentSpecAst::Line { prefix } => {
                if prefix.value.is_empty() {
                    return Err(LowerError::new("comment marker must not be empty", prefix.span));
                }

                lowered.push(CommentSpec::Line {
                    prefix: prefix.value.clone(),
                });
            }
            CommentSpecAst::Block { start, end } => {
                if start.value.is_empty() {
                    return Err(LowerError::new("comment start marker must not be empty", start.span));
                }

                if end.value.is_empty() {
                    return Err(LowerError::new("comment end marker must not be empty", end.span));
                }

                lowered.push(CommentSpec::Block {
                    start: start.value.clone(),
                    end: end.value.clone(),
                });
            }
        }
    }

    Ok(lowered)
}

fn intern_token(tokens: &mut Vec<TokenDef>, literal: &str) -> TokenId {
    if let Some(existing) = tokens.iter().find(|def| def.literal == literal) {
        return existing.id;
    }

    let id = TokenId(u32::try_from(tokens.len()).expect("token table exceeds u32::MAX"));
    tokens.push(TokenDef {
        id,
        literal: literal.to_string(),
    });

    id
}

#[cfg(test)]
mod tests {
    use super::lower_source;
    use crate::{Interner, Severity, Span, TokenId, parse_definition};

    const SAMPLE: &str = r#"
source txt from "**/*.txt" {
  warn NO_TODO
    forbid "TODO"
    message "Remove TODO."
}
"#;

    #[test]
    fn lower_source_interns_source_name() {
        // Arrange.
        let ast = parse_definition(SAMPLE).unwrap();
        let mut interner = Interner::new();

        // Act.
        let plan = lower_source(&ast, &mut interner).unwrap();

        // Assert.
        assert_eq!(interner.resolve(plan.name), "txt");
    }

    #[test]
    fn lower_source_preserves_includes() {
        // Arrange.
        let ast = parse_definition(SAMPLE).unwrap();
        let mut interner = Interner::new();

        // Act.
        let plan = lower_source(&ast, &mut interner).unwrap();

        // Assert.
        assert_eq!(plan.includes, vec!["**/*.txt"]);
    }

    #[test]
    fn lower_source_preserves_excludes() {
        // Arrange.
        let source = r#"source txt from "**/*.txt" excluding "**/gen/**" {}"#;
        let ast = parse_definition(source).unwrap();
        let mut interner = Interner::new();

        // Act.
        let plan = lower_source(&ast, &mut interner).unwrap();

        // Assert.
        assert_eq!(plan.excludes, vec!["**/gen/**"]);
    }

    #[test]
    fn matches_path_included_file_returns_true() {
        // Arrange.
        let source = r#"source notes from "**/*.txt", "**/*.md" excluding "**/gen/**" {}"#;
        let ast = parse_definition(source).unwrap();
        let mut interner = Interner::new();
        let plan = lower_source(&ast, &mut interner).unwrap();

        // Act.
        let matched = plan.matches_path("docs/readme.md");

        // Assert.
        assert!(matched);
    }

    #[test]
    fn matches_path_excluded_file_returns_false() {
        // Arrange.
        let source = r#"source notes from "**/*.txt" excluding "**/gen/**" {}"#;
        let ast = parse_definition(source).unwrap();
        let mut interner = Interner::new();
        let plan = lower_source(&ast, &mut interner).unwrap();

        // Act.
        let matched = plan.matches_path("src/gen/notes.txt");

        // Assert.
        assert!(!matched);
    }

    #[test]
    fn matches_path_non_matching_file_returns_false() {
        // Arrange.
        let ast = parse_definition(SAMPLE).unwrap();
        let mut interner = Interner::new();
        let plan = lower_source(&ast, &mut interner).unwrap();

        // Act.
        let matched = plan.matches_path("src/main.rs");

        // Assert.
        assert!(!matched);
    }

    #[test]
    fn lower_source_registers_literal_token_with_id_zero() {
        // Arrange.
        let ast = parse_definition(SAMPLE).unwrap();
        let mut interner = Interner::new();

        // Act.
        let plan = lower_source(&ast, &mut interner).unwrap();

        // Assert.
        assert_eq!(plan.tokens[0].id, TokenId(0));
    }

    #[test]
    fn lower_source_interns_rule_id_and_metadata() {
        // Arrange.
        let ast = parse_definition(SAMPLE).unwrap();
        let mut interner = Interner::new();

        // Act.
        let plan = lower_source(&ast, &mut interner).unwrap();

        // Assert.
        let rule = &plan.rules[0];

        assert_eq!(
            (
                interner.resolve(rule.id),
                rule.severity,
                rule.token_ids.as_slice(),
                rule.message.as_str()
            ),
            ("NO_TODO", Severity::Warn, [TokenId(0)].as_slice(), "Remove TODO.")
        );
    }

    #[test]
    fn lower_source_preserves_rule_excludes() {
        // Arrange.
        let source = r#"source txt from "**/*.txt" { warn NO_TODO forbid "TODO" excluding "**/gen/**" message "m" }"#;
        let ast = parse_definition(source).unwrap();
        let mut interner = Interner::new();

        // Act.
        let plan = lower_source(&ast, &mut interner).unwrap();

        // Assert.
        assert_eq!(plan.rules[0].excludes, vec!["**/gen/**"]);
    }

    #[test]
    fn lower_source_preserves_comments() {
        // Arrange.
        let source = r#"source cs from "**/*.cs" { ignore comments "//", "/*".."*/" }"#;
        let ast = parse_definition(source).unwrap();
        let mut interner = Interner::new();

        // Act.
        let plan = lower_source(&ast, &mut interner).unwrap();

        // Assert.
        assert_eq!(plan.comments.len(), 2);
    }

    #[test]
    fn lower_source_empty_comment_marker_returns_error() {
        // Arrange.
        let source = r#"source cs from "**/*.cs" { ignore comments "" }"#;
        let ast = parse_definition(source).unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(err.message, "comment marker must not be empty");
    }

    #[test]
    fn lower_source_duplicate_literal_reuses_token_id() {
        // Arrange.
        let source = r#"
source txt from "*.txt" {
  warn FIRST  forbid "TODO" message "First."
  error SECOND forbid "TODO" message "Second."
}
"#;
        let ast = parse_definition(source).unwrap();
        let mut interner = Interner::new();

        // Act.
        let plan = lower_source(&ast, &mut interner).unwrap();

        // Assert.
        assert_eq!(plan.tokens.len(), 1);
    }

    #[test]
    fn lower_source_empty_literal_returns_error_with_span() {
        // Arrange.
        let source = r#"source txt from "*.txt" { warn R forbid "" message "m" }"#;
        let ast = parse_definition(source).unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(err.span, Span::new(40, 42));
    }
}
