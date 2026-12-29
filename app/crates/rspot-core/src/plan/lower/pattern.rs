// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Pattern-item and sub-pattern lowering into [`RuleStep`] sequences.
use std::collections::{BTreeSet, HashMap};

use super::super::{LowerError, RuleStep, TokenDef, TokenPattern};
use super::LowerCtx;
use crate::{BuiltinToken, PatternItemAst, Span, TokenId};

/// Remaps global pattern indices to a sub-pattern's own local pattern table.
pub(super) struct LocalPatterns {
    bodies: Vec<RuleStep>,
    indices: HashMap<usize, usize>,
}

/// Self-contained sub-pattern whose steps and pattern bodies reference only its own tables.
pub(super) struct LoweredSubPattern {
    pub(super) steps: Vec<RuleStep>,
    pub(super) tokens: Vec<TokenDef>,
    pub(super) patterns: Vec<RuleStep>,
}

/// Lowers a sub-pattern into self-contained `steps`, `tokens`, and `patterns`.
pub(super) fn lower_subpattern(items: &[PatternItemAst], ctx: &LowerCtx<'_>) -> Result<LoweredSubPattern, LowerError> {
    let mut tokens = Vec::new();
    let mut local = LocalPatterns {
        bodies: Vec::new(),
        indices: HashMap::new(),
    };
    let steps = lower_rule_steps(items, ctx, &mut tokens, Some(&mut local))?;

    Ok(LoweredSubPattern {
        steps,
        tokens,
        patterns: local.bodies,
    })
}

/// Lowers a reference to a named pattern, registering its body locally when lowering a sub-pattern.
pub(super) fn lower_named_pattern(
    global_idx: usize,
    ctx: &LowerCtx<'_>,
    tokens: &mut Vec<TokenDef>,
    local: Option<&mut LocalPatterns>,
) -> Result<RuleStep, LowerError> {
    let Some(local) = local else {
        return Ok(RuleStep::Pattern(global_idx));
    };

    if let Some(&local_idx) = local.indices.get(&global_idx) {
        return Ok(RuleStep::Pattern(local_idx));
    }

    // Reserve the slot before recursing so direct and mutual recursion terminate.
    let local_idx = local.bodies.len();
    local.bodies.push(RuleStep::Seq(Vec::new()));
    local.indices.insert(global_idx, local_idx);
    let body = lower_pattern_item(&ctx.pattern_decls[global_idx].body, ctx, tokens, Some(local))?;
    local.bodies[local_idx] = body;

    Ok(RuleStep::Pattern(local_idx))
}

pub(super) fn validate_guaranteed_captures(
    items: &[PatternItemAst],
    fallback_span: crate::Span,
) -> Result<BTreeSet<String>, LowerError> {
    let mut caps = BTreeSet::new();

    for item in items {
        caps.extend(collect_item_captures(item, fallback_span)?);
    }

    Ok(caps)
}

fn collect_item_captures(item: &PatternItemAst, fallback_span: crate::Span) -> Result<BTreeSet<String>, LowerError> {
    match item {
        PatternItemAst::Capture { name, name_span, inner } => {
            let mut caps = collect_item_captures(inner, *name_span)?;
            caps.insert(name.clone());

            Ok(caps)
        }
        PatternItemAst::Seq(items) => validate_guaranteed_captures(items, fallback_span),
        PatternItemAst::OneOrMore(inner) => collect_item_captures(inner, fallback_span),
        PatternItemAst::Optional(inner) | PatternItemAst::ZeroOrMore(inner) => {
            let inner_caps = collect_item_captures(inner, fallback_span)?;

            if let Some(first) = inner_caps.first() {
                return Err(LowerError::new(
                    format!("capture '{first}' inside an optional group is not guaranteed to match"),
                    fallback_span,
                ));
            }

            Ok(BTreeSet::new())
        }
        PatternItemAst::Alt(branches) => {
            let mut iter = branches.iter();
            let Some(first_branch) = iter.next() else {
                return Ok(BTreeSet::new());
            };

            let first_caps = collect_item_captures(first_branch, fallback_span)?;
            let mut common = first_caps.clone();
            let mut all = first_caps;

            for branch in iter {
                let branch_caps = collect_item_captures(branch, fallback_span)?;
                common.retain(|name| branch_caps.contains(name));
                all.extend(branch_caps);
            }

            if let Some(missing) = all.difference(&common).next() {
                return Err(LowerError::new(
                    format!("capture '{missing}' is not bound on every alternation branch"),
                    fallback_span,
                ));
            }

            Ok(common)
        }
        PatternItemAst::Lookahead { inner, span, .. } | PatternItemAst::Lookbehind { inner, span, .. } => {
            let inner_caps = collect_item_captures(inner, *span)?;

            if let Some(first) = inner_caps.first() {
                return Err(LowerError::new(
                    format!("capture '{first}' is not allowed inside a lookahead/lookbehind assertion"),
                    *span,
                ));
            }

            Ok(BTreeSet::new())
        }
        PatternItemAst::Literal(_)
        | PatternItemAst::Builtin { .. }
        | PatternItemAst::Named { .. }
        | PatternItemAst::Ellipsis { .. } => Ok(BTreeSet::new()),
    }
}

pub(super) fn lower_rule_steps(
    items: &[PatternItemAst],
    ctx: &LowerCtx<'_>,
    tokens: &mut Vec<TokenDef>,
    mut local: Option<&mut LocalPatterns>,
) -> Result<Vec<RuleStep>, LowerError> {
    let mut steps = Vec::with_capacity(items.len());

    for (index, item) in items.iter().enumerate() {
        if let PatternItemAst::Ellipsis { span } = item {
            if index == 0 {
                return Err(LowerError::new("'...' cannot start a pattern", *span));
            }

            if index + 1 == items.len() {
                return Err(LowerError::new("'...' must be followed by an anchor token", *span));
            }

            if matches!(steps.last(), Some(RuleStep::Skip)) {
                return Err(LowerError::new("consecutive '...' skips are not allowed", *span));
            }

            steps.push(RuleStep::Skip);
            continue;
        }

        steps.push(lower_pattern_item(item, ctx, tokens, local.as_deref_mut())?);
    }

    Ok(steps)
}

fn register_delim_step(open: &str, close: &str, tokens: &mut Vec<TokenDef>) -> RuleStep {
    let open_id = intern_token(tokens, TokenPattern::Literal(open.to_string()));
    let close_id = intern_token(tokens, TokenPattern::Literal(close.to_string()));

    RuleStep::Delim {
        open: open_id,
        close: close_id,
    }
}

pub(super) fn lower_pattern_item(
    item: &PatternItemAst,
    ctx: &LowerCtx<'_>,
    tokens: &mut Vec<TokenDef>,
    mut local: Option<&mut LocalPatterns>,
) -> Result<RuleStep, LowerError> {
    let pattern = match item {
        PatternItemAst::Literal(literal) => {
            if literal.value.is_empty() {
                return Err(LowerError::new("forbidden literal must not be empty", literal.span));
            }

            TokenPattern::Literal(literal.value.clone())
        }
        PatternItemAst::Builtin { kind, .. } => return Ok(lower_builtin_pattern(*kind, tokens)),
        PatternItemAst::Named { name, span } => {
            return lower_named_token_or_pattern(name, *span, ctx, tokens, local);
        }
        PatternItemAst::Ellipsis { span } => {
            return Err(LowerError::new(
                "'...' must appear directly between anchor tokens",
                *span,
            ));
        }
        PatternItemAst::Seq(items) => {
            return Ok(RuleStep::Seq(lower_rule_steps(items, ctx, tokens, local)?));
        }
        PatternItemAst::Alt(branches) => {
            let mut lowered = Vec::with_capacity(branches.len());

            for branch in branches {
                lowered.push(lower_pattern_item(branch, ctx, tokens, local.as_deref_mut())?);
            }

            return Ok(RuleStep::Alt(lowered));
        }
        PatternItemAst::Optional(inner) => {
            return Ok(RuleStep::Optional(Box::new(lower_pattern_item(
                inner, ctx, tokens, local,
            )?)));
        }
        PatternItemAst::ZeroOrMore(inner) => {
            return Ok(RuleStep::ZeroOrMore(Box::new(lower_pattern_item(
                inner, ctx, tokens, local,
            )?)));
        }
        PatternItemAst::OneOrMore(inner) => {
            return Ok(RuleStep::OneOrMore(Box::new(lower_pattern_item(
                inner, ctx, tokens, local,
            )?)));
        }
        PatternItemAst::Capture { name, inner, .. } => {
            return Ok(RuleStep::Capture {
                name: name.clone(),
                inner: Box::new(lower_pattern_item(inner, ctx, tokens, local)?),
            });
        }
        PatternItemAst::Lookahead { negated, inner, .. } => {
            return Ok(RuleStep::Lookahead {
                negated: *negated,
                inner: Box::new(lower_pattern_item(inner, ctx, tokens, local)?),
            });
        }
        PatternItemAst::Lookbehind { negated, inner, .. } => {
            return Ok(RuleStep::Lookbehind {
                negated: *negated,
                inner: Box::new(lower_pattern_item(inner, ctx, tokens, local)?),
            });
        }
    };

    Ok(RuleStep::Token(intern_token(tokens, pattern)))
}

fn lower_builtin_pattern(kind: BuiltinToken, tokens: &mut Vec<TokenDef>) -> RuleStep {
    let pattern = match kind {
        BuiltinToken::Ident => TokenPattern::Ident,
        BuiltinToken::Int => TokenPattern::Int,
        BuiltinToken::Str => TokenPattern::Str,
        BuiltinToken::Newline => TokenPattern::Newline,
        BuiltinToken::Parens => return register_delim_step("(", ")", tokens),
        BuiltinToken::Braces => return register_delim_step("{", "}", tokens),
        BuiltinToken::Brackets => return register_delim_step("[", "]", tokens),
    };

    RuleStep::Token(intern_token(tokens, pattern))
}

fn lower_named_token_or_pattern(
    name: &str,
    span: Span,
    ctx: &LowerCtx<'_>,
    tokens: &mut Vec<TokenDef>,
    local: Option<&mut LocalPatterns>,
) -> Result<RuleStep, LowerError> {
    if let Some(expr) = ctx.custom_tokens.get(name) {
        return Ok(RuleStep::Token(intern_token(
            tokens,
            TokenPattern::Custom(expr.clone()),
        )));
    }

    if let Some(&idx) = ctx.pattern_indices.get(name) {
        return lower_named_pattern(idx, ctx, tokens, local);
    }

    Err(LowerError::new(format!("unknown token or pattern '{name}'"), span))
}

pub(super) fn intern_token(tokens: &mut Vec<TokenDef>, pattern: TokenPattern) -> TokenId {
    if let Some(existing) = tokens.iter().find(|def| def.pattern == pattern) {
        return existing.id;
    }

    let id = TokenId(u32::try_from(tokens.len()).expect("token table exceeds u32::MAX"));
    tokens.push(TokenDef { id, pattern });

    id
}
