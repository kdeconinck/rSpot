// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowering and overlap validation for tokens, comments, strings, and interpolations.
use std::collections::HashMap;

use super::super::{CommentSpec, InterpSpec, LowerError, StringEscape, StringSpec, TokenDef, TokenExpr, TokenPattern};
use crate::{CommentSpecAst, InterpSpecAst, Span, StringSpecAst, TokenDeclAst, TokenExprAst};

/// Rejects custom `token` definitions that can swallow other tokens or compete unpredictably in the shared lexer.
pub(super) fn validate_custom_token_overlaps(tokens: &[TokenDef], decls: &[TokenDeclAst]) -> Result<(), LowerError> {
    let custom_defs: Vec<&TokenExpr> = tokens
        .iter()
        .filter_map(|def| match &def.pattern {
            TokenPattern::Custom(expr) => Some(expr),
            _ => None,
        })
        .collect();

    if custom_defs.is_empty() {
        return Ok(());
    }

    let first_span = decls.first().map_or(Span::new(0, 0), |decl| decl.name_span);

    // Check pairs of custom tokens for overlapping starting characters.
    for (i, left) in custom_defs.iter().enumerate() {
        for right in &custom_defs[i + 1..] {
            if let Some(ch) = find_shared_start_char(left, right) {
                return Err(LowerError::new(
                    format!(
                        "custom tokens overlap at starting character '{ch}'; \
                         combine them or make their prefixes disjoint"
                    ),
                    first_span,
                ));
            }
        }
    }

    // Check whether a custom token can swallow a registered punctuation/symbol literal.
    for expr in &custom_defs {
        for def in tokens {
            let TokenPattern::Literal(lit) = &def.pattern else {
                continue;
            };

            if lit.chars().any(char::is_alphanumeric) {
                continue;
            }

            if expr_can_contain_literal(expr, lit) {
                return Err(LowerError::new(
                    format!(
                        "custom token can match symbol literal '{lit}' used by another rule; \
                         restrict its character classes so rules do not interfere"
                    ),
                    first_span,
                ));
            }
        }
    }

    Ok(())
}

fn find_shared_start_char(left: &TokenExpr, right: &TokenExpr) -> Option<char> {
    // Scan ASCII printable range plus underscore/tab/newline as a fast, deterministic overlap check.
    ('\x01'..='\x7f').find(|&ch| expr_can_start_with(left, ch) && expr_can_start_with(right, ch))
}

fn expr_can_start_with(expr: &TokenExpr, ch: char) -> bool {
    match expr {
        TokenExpr::Char(expected) => ch == *expected,
        TokenExpr::Range { start, end } => ch >= *start && ch <= *end,
        TokenExpr::Literal(lit) => lit.starts_with(ch),
        TokenExpr::Negated(inner) => !inner.matches_char(ch),
        TokenExpr::Alt(items) => items.iter().any(|item| expr_can_start_with(item, ch)),
        TokenExpr::Optional(inner) | TokenExpr::ZeroOrMore(inner) | TokenExpr::OneOrMore(inner) => {
            expr_can_start_with(inner, ch)
        }
        TokenExpr::Seq(items) => {
            for item in items {
                if expr_can_start_with(item, ch) {
                    return true;
                }

                if !expr_is_nullable(item) {
                    break;
                }
            }

            false
        }
    }
}

fn expr_is_nullable(expr: &TokenExpr) -> bool {
    match expr {
        TokenExpr::Optional(_) | TokenExpr::ZeroOrMore(_) => true,
        TokenExpr::Literal(lit) => lit.is_empty(),
        TokenExpr::Alt(items) => items.iter().any(expr_is_nullable),
        TokenExpr::Seq(items) => items.iter().all(expr_is_nullable),
        _ => false,
    }
}

fn expr_can_contain_literal(expr: &TokenExpr, lit: &str) -> bool {
    let mut chars = lit.chars();
    let Some(first) = chars.next() else {
        return false;
    };

    if chars.next().is_some() {
        // Multi-char symbol literals: check direct literal match inside the expression tree.
        return match expr {
            TokenExpr::Literal(text) => text.contains(lit),
            TokenExpr::Seq(items) | TokenExpr::Alt(items) => {
                items.iter().any(|item| expr_can_contain_literal(item, lit))
            }
            TokenExpr::Optional(inner) | TokenExpr::ZeroOrMore(inner) | TokenExpr::OneOrMore(inner) => {
                expr_can_contain_literal(inner, lit)
            }
            _ => false,
        };
    }

    match expr {
        TokenExpr::Char(expected) => *expected == first,
        TokenExpr::Range { start, end } => first >= *start && first <= *end,
        TokenExpr::Literal(text) => text.contains(first),
        TokenExpr::Negated(inner) => !inner.matches_char(first),
        TokenExpr::Seq(items) | TokenExpr::Alt(items) => items.iter().any(|item| expr_can_contain_literal(item, lit)),
        TokenExpr::Optional(inner) | TokenExpr::ZeroOrMore(inner) | TokenExpr::OneOrMore(inner) => {
            expr_can_contain_literal(inner, lit)
        }
    }
}

pub(super) fn lower_interpolations(specs: &[InterpSpecAst]) -> Result<Vec<InterpSpec>, LowerError> {
    let mut lowered = Vec::with_capacity(specs.len());

    for spec in specs {
        let Some(end_char) = spec.prefix.value.chars().next_back() else {
            return Err(LowerError::new(
                "interpolated string prefix must not be empty",
                spec.prefix.span,
            ));
        };

        let Some(open_char) = spec.expr_open.value.chars().next_back() else {
            return Err(LowerError::new(
                "interpolation opening delimiter must not be empty",
                spec.expr_open.span,
            ));
        };

        let expr_close = match open_char {
            '{' => '}',
            '(' => ')',
            '[' => ']',
            other => {
                return Err(LowerError::new(
                    format!("unsupported interpolation delimiter '{other}'; expected '{{', '(', or '['"),
                    spec.expr_open.span,
                ));
            }
        };

        lowered.push(InterpSpec {
            prefix: spec.prefix.value.clone(),
            end: end_char.to_string(),
            expr_open: spec.expr_open.value.clone(),
            nest_open: open_char,
            expr_close,
            escape: StringEscape::Backslash,
        });
    }

    Ok(lowered)
}

pub(super) fn lower_strings(specs: &[StringSpecAst]) -> Result<Vec<StringSpec>, LowerError> {
    let mut lowered = Vec::with_capacity(specs.len());

    for spec in specs {
        if spec.start.value.is_empty() {
            return Err(LowerError::new("string delimiter must not be empty", spec.start.span));
        }

        let end = match &spec.end {
            Some(end_lit) => {
                if end_lit.value.is_empty() {
                    return Err(LowerError::new("string end delimiter must not be empty", end_lit.span));
                }

                end_lit.value.clone()
            }
            None => spec.start.value.clone(),
        };

        let escape = if end != spec.start.value {
            StringEscape::DoubledEnd
        } else if spec.start.value == "`" {
            StringEscape::None
        } else {
            StringEscape::Backslash
        };

        lowered.push(StringSpec {
            start: spec.start.value.clone(),
            end,
            escape,
        });
    }

    Ok(lowered)
}

pub(super) fn lower_token_decls(decls: &[TokenDeclAst]) -> Result<HashMap<String, TokenExpr>, LowerError> {
    let mut lowered = HashMap::with_capacity(decls.len());

    for decl in decls {
        if lowered.contains_key(&decl.name) {
            return Err(LowerError::new(
                format!("duplicate token '{}'", decl.name),
                decl.name_span,
            ));
        }

        lowered.insert(decl.name.clone(), lower_token_expr(&decl.expr)?);
    }

    Ok(lowered)
}

pub(super) fn lower_token_expr(ast: &TokenExprAst) -> Result<TokenExpr, LowerError> {
    match ast {
        TokenExprAst::Char { ch, .. } => Ok(TokenExpr::Char(*ch)),
        TokenExprAst::Range { start, end, span } => {
            if start > end {
                return Err(LowerError::new(
                    format!("character range '{start}'..'{end}' is reversed"),
                    *span,
                ));
            }

            Ok(TokenExpr::Range {
                start: *start,
                end: *end,
            })
        }
        TokenExprAst::Literal { value, span } => {
            if value.is_empty() {
                return Err(LowerError::new("token literal must not be empty", *span));
            }

            Ok(TokenExpr::Literal(value.clone()))
        }
        TokenExprAst::Negated { inner, span } => {
            let lowered = lower_token_expr(inner)?;

            if !is_char_class(&lowered) {
                return Err(LowerError::new(
                    "negation '~' can only be applied to a single-character class",
                    *span,
                ));
            }

            Ok(TokenExpr::Negated(Box::new(lowered)))
        }
        TokenExprAst::Seq(items) => Ok(TokenExpr::Seq(
            items.iter().map(lower_token_expr).collect::<Result<Vec<_>, _>>()?,
        )),
        TokenExprAst::Alt(items) => Ok(TokenExpr::Alt(
            items.iter().map(lower_token_expr).collect::<Result<Vec<_>, _>>()?,
        )),
        TokenExprAst::Optional(inner) => Ok(TokenExpr::Optional(Box::new(lower_token_expr(inner)?))),
        TokenExprAst::ZeroOrMore(inner) => Ok(TokenExpr::ZeroOrMore(Box::new(lower_token_expr(inner)?))),
        TokenExprAst::OneOrMore(inner) => Ok(TokenExpr::OneOrMore(Box::new(lower_token_expr(inner)?))),
    }
}

fn is_char_class(expr: &TokenExpr) -> bool {
    match expr {
        TokenExpr::Char(_) | TokenExpr::Range { .. } => true,
        TokenExpr::Negated(inner) => is_char_class(inner),
        TokenExpr::Alt(items) => items.iter().all(is_char_class),
        _ => false,
    }
}

pub(super) fn lower_comments(specs: &[CommentSpecAst]) -> Result<Vec<CommentSpec>, LowerError> {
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
