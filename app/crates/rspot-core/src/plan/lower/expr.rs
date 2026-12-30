// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Expression lowering, cross-fact validation, and span-ordering checks.
use std::collections::{BTreeSet, HashMap};

use super::super::{CrossFactQuery, DerivedKeyPair, LowerError, MessageTemplate, ResolveQuery, TokenExpr, WhereExpr};
use super::LowerCtx;
use super::pattern::lower_subpattern;
use crate::{CrossFactQueryAst, ExprAst, LiteralAst, PatternDeclAst, Span};

pub(super) fn collect_pattern_indices(
    decls: &[PatternDeclAst],
    custom_tokens: &HashMap<String, TokenExpr>,
) -> Result<HashMap<String, usize>, LowerError> {
    let mut indices = HashMap::with_capacity(decls.len());

    for (index, decl) in decls.iter().enumerate() {
        if custom_tokens.contains_key(&decl.name) {
            return Err(LowerError::new(
                format!("pattern '{}' conflicts with a token of the same name", decl.name),
                decl.name_span,
            ));
        }

        if indices.contains_key(&decl.name) {
            return Err(LowerError::new(
                format!("duplicate pattern '{}'", decl.name),
                decl.name_span,
            ));
        }

        indices.insert(decl.name.clone(), index);
    }

    Ok(indices)
}

/// Rejects ordering comparisons (`<`, `<=`, `>`, `>=`) on `span` metadata, suggesting `start` and `end`.
pub(crate) fn reject_span_ordering(expr: &ExprAst, span_meta: &BTreeSet<String>) -> Result<(), LowerError> {
    if span_meta.is_empty() {
        return Ok(());
    }

    match expr {
        ExprAst::Compare { op, left, right } => {
            check_compare_span_ordering(*op, left, right, span_meta)?;

            reject_span_ordering_slice(&[left.as_ref(), right.as_ref()], span_meta)
        }
        ExprAst::Not(inner) => reject_span_ordering(inner, span_meta),
        ExprAst::In { value, items, .. } => {
            reject_span_ordering(value, span_meta)?;

            reject_span_ordering_all(items, span_meta)
        }
        ExprAst::And(left, right)
        | ExprAst::Or(left, right)
        | ExprAst::Concat(left, right)
        | ExprAst::Sub(left, right) => reject_span_ordering_slice(&[left.as_ref(), right.as_ref()], span_meta),
        ExprAst::Call { receiver, args, .. } => {
            reject_span_ordering(receiver, span_meta)?;

            reject_span_ordering_all(args, span_meta)
        }
        ExprAst::Quantify { var, predicate, .. } | ExprAst::QuantifyPattern { var, predicate, .. } => {
            reject_span_ordering_quantify(var, predicate, span_meta)
        }
        ExprAst::Item { index, .. } => reject_span_ordering(index, span_meta),
        ExprAst::Resolve { text, .. } => reject_span_ordering(text, span_meta),
        ExprAst::CallDefine { args, .. } => reject_span_ordering_all(args, span_meta),
        _ => Ok(()),
    }
}

fn reject_span_ordering_all(exprs: &[ExprAst], span_meta: &BTreeSet<String>) -> Result<(), LowerError> {
    for expr in exprs {
        reject_span_ordering(expr, span_meta)?;
    }

    Ok(())
}

fn reject_span_ordering_slice(exprs: &[&ExprAst], span_meta: &BTreeSet<String>) -> Result<(), LowerError> {
    for expr in exprs {
        reject_span_ordering(expr, span_meta)?;
    }

    Ok(())
}

fn reject_span_ordering_quantify(
    var: &str,
    predicate: &ExprAst,
    span_meta: &BTreeSet<String>,
) -> Result<(), LowerError> {
    if !span_meta.contains(var) {
        return reject_span_ordering(predicate, span_meta);
    }

    let mut inner_meta = span_meta.clone();

    inner_meta.remove(var);

    reject_span_ordering(predicate, &inner_meta)
}

fn check_compare_span_ordering(
    op: crate::CmpOp,
    left: &ExprAst,
    right: &ExprAst,
    span_meta: &BTreeSet<String>,
) -> Result<(), LowerError> {
    if !matches!(
        op,
        crate::CmpOp::Lt | crate::CmpOp::LtEq | crate::CmpOp::Gt | crate::CmpOp::GtEq
    ) {
        return Ok(());
    }

    for operand in [left, right] {
        if let ExprAst::Capture { name, span } = operand
            && span_meta.contains(name)
        {
            return Err(LowerError::new(
                format!(
                    "cannot use ordering comparison on '{name}' because span is text; \
                     use 'start' or 'end' instead"
                ),
                *span,
            ));
        }
    }

    Ok(())
}

pub(crate) fn lower_expr(
    ast: &ExprAst,
    allowed: &BTreeSet<String>,
    ctx: &LowerCtx<'_>,
) -> Result<WhereExpr, LowerError> {
    match ast {
        ExprAst::String(text) => Ok(WhereExpr::String(text.clone())),
        ExprAst::Int(num) => Ok(WhereExpr::Int(*num)),
        ExprAst::Bool(flag) => Ok(WhereExpr::Bool(*flag)),
        ExprAst::Capture { name, span } => lower_capture(name, *span, allowed),
        ExprAst::Not(inner) => Ok(WhereExpr::Not(Box::new(lower_expr(inner, allowed, ctx)?))),
        ExprAst::Compare { op, left, right } => Ok(WhereExpr::Compare {
            op: *op,
            left: Box::new(lower_expr(left, allowed, ctx)?),
            right: Box::new(lower_expr(right, allowed, ctx)?),
        }),
        ExprAst::In { value, items, negated } => lower_in(value, items, *negated, allowed, ctx),
        ExprAst::And(left, right) => lower_pair(left, right, allowed, ctx, WhereExpr::And),
        ExprAst::Or(left, right) => lower_pair(left, right, allowed, ctx, WhereExpr::Or),
        ExprAst::Concat(left, right) => lower_pair(left, right, allowed, ctx, WhereExpr::Concat),
        ExprAst::Sub(left, right) => lower_pair(left, right, allowed, ctx, WhereExpr::Sub),
        ExprAst::Call {
            receiver, method, args, ..
        } => lower_call(receiver, *method, args, allowed, ctx),
        ExprAst::Contains { .. } | ExprAst::Count { .. } => lower_scoped_pattern_expr(ast, allowed, ctx),
        ExprAst::Quantify { .. } | ExprAst::Item { .. } | ExprAst::ItemCount { .. } => {
            lower_group_item_expr(ast, allowed, ctx)
        }
        ExprAst::QuantifyPattern { .. } => lower_quantify_pattern_expr(ast, allowed, ctx),
        ExprAst::HasComment { target, target_span } => {
            check_capture_allowed(target, *target_span, allowed)?;

            Ok(WhereExpr::HasComment { target: target.clone() })
        }
        ExprAst::GroupSum { span, .. } => Err(LowerError::new(
            "group 'sum(field)' can only be used in a 'group' rule",
            *span,
        )),
        ExprAst::GroupCount { span, .. } => Err(LowerError::new(
            "group 'count(...)' can only be used in a 'group' rule",
            *span,
        )),
        ExprAst::ExistsFact { query } => Ok(WhereExpr::ExistsFact {
            query: lower_cross_fact_query(query, allowed)?,
        }),
        ExprAst::CountFact { query } => Ok(WhereExpr::CountFact {
            query: lower_cross_fact_query(query, allowed)?,
        }),
        ExprAst::SumFact { query, field } => Ok(WhereExpr::SumFact {
            query: lower_cross_fact_query(query, allowed)?,
            field: field.value.clone(),
            field_span: field.span,
        }),
        ExprAst::LookupFact { query, field } => Ok(WhereExpr::LookupFact {
            query: lower_cross_fact_query(query, allowed)?,
            field: field.value.clone(),
            field_span: field.span,
        }),
        ExprAst::CallDefine { name, span, .. } => Err(LowerError::new(format!("unknown definition '{name}'"), *span)),
        ExprAst::Format { template } => Ok(WhereExpr::Format(MessageTemplate::compile(
            &template.value,
            allowed,
            template.span,
        )?)),
        ExprAst::Resolve { .. } => lower_resolve_expr(ast, allowed, ctx),
    }
}

fn lower_capture(name: &str, span: Span, allowed: &BTreeSet<String>) -> Result<WhereExpr, LowerError> {
    check_capture_allowed(name, span, allowed)?;

    Ok(WhereExpr::Capture(name.to_string()))
}

fn lower_pair(
    left: &ExprAst,
    right: &ExprAst,
    allowed: &BTreeSet<String>,
    ctx: &LowerCtx<'_>,
    build: fn(Box<WhereExpr>, Box<WhereExpr>) -> WhereExpr,
) -> Result<WhereExpr, LowerError> {
    Ok(build(
        Box::new(lower_expr(left, allowed, ctx)?),
        Box::new(lower_expr(right, allowed, ctx)?),
    ))
}

fn lower_in(
    value: &ExprAst,
    items: &[ExprAst],
    negated: bool,
    allowed: &BTreeSet<String>,
    ctx: &LowerCtx<'_>,
) -> Result<WhereExpr, LowerError> {
    let items = items
        .iter()
        .map(|item| lower_expr(item, allowed, ctx))
        .collect::<Result<Vec<_>, _>>()?;

    Ok(WhereExpr::In {
        value: Box::new(lower_expr(value, allowed, ctx)?),
        items,
        negated,
    })
}

fn lower_call(
    receiver: &ExprAst,
    method: crate::StringMethod,
    args: &[ExprAst],
    allowed: &BTreeSet<String>,
    ctx: &LowerCtx<'_>,
) -> Result<WhereExpr, LowerError> {
    let lowered_args = args
        .iter()
        .map(|expr| lower_expr(expr, allowed, ctx))
        .collect::<Result<Vec<_>, _>>()?;

    Ok(WhereExpr::Call {
        receiver: Box::new(lower_expr(receiver, allowed, ctx)?),
        method,
        args: lowered_args,
    })
}

fn lower_scoped_pattern_expr(
    ast: &ExprAst,
    allowed: &BTreeSet<String>,
    ctx: &LowerCtx<'_>,
) -> Result<WhereExpr, LowerError> {
    match ast {
        ExprAst::Contains {
            target,
            target_span,
            pattern,
            negated,
        } => {
            check_capture_allowed(target, *target_span, allowed)?;
            let sub = lower_subpattern(pattern, ctx)?;

            Ok(WhereExpr::Contains {
                target: target.clone(),
                steps: sub.steps,
                tokens: sub.tokens,
                patterns: sub.patterns,
                negated: *negated,
            })
        }
        ExprAst::Count {
            target,
            target_span,
            pattern,
        } => {
            check_capture_allowed(target, *target_span, allowed)?;
            let sub = lower_subpattern(pattern, ctx)?;

            Ok(WhereExpr::Count {
                target: target.clone(),
                steps: sub.steps,
                tokens: sub.tokens,
                patterns: sub.patterns,
            })
        }
        _ => unreachable!("called only for Contains or Count"),
    }
}

fn lower_group_item_expr(
    ast: &ExprAst,
    allowed: &BTreeSet<String>,
    ctx: &LowerCtx<'_>,
) -> Result<WhereExpr, LowerError> {
    match ast {
        ExprAst::Quantify { .. } => lower_quantify_expr(ast, allowed, ctx),
        ExprAst::Item {
            target,
            target_span,
            separator,
            separator_span,
            index,
        } => {
            check_capture_allowed(target, *target_span, allowed)?;
            check_non_empty_separator(separator, *separator_span)?;

            Ok(WhereExpr::Item {
                target: target.clone(),
                separator: separator.clone(),
                index: Box::new(lower_expr(index, allowed, ctx)?),
            })
        }
        ExprAst::ItemCount {
            target,
            target_span,
            separator,
            separator_span,
        } => {
            check_capture_allowed(target, *target_span, allowed)?;
            check_non_empty_separator(separator, *separator_span)?;

            Ok(WhereExpr::ItemCount {
                target: target.clone(),
                separator: separator.clone(),
            })
        }
        _ => unreachable!("called only for Quantify, Item, or ItemCount"),
    }
}

fn lower_quantify_expr(ast: &ExprAst, allowed: &BTreeSet<String>, ctx: &LowerCtx<'_>) -> Result<WhereExpr, LowerError> {
    let ExprAst::Quantify {
        kind,
        var,
        target,
        target_span,
        separator,
        separator_span,
        predicate,
    } = ast
    else {
        unreachable!("called only for Quantify");
    };

    check_capture_allowed(target, *target_span, allowed)?;
    check_non_empty_separator(separator, *separator_span)?;
    let mut inner_allowed = allowed.clone();

    inner_allowed.insert(var.clone());

    Ok(WhereExpr::Quantify {
        kind: *kind,
        var: var.clone(),
        target: target.clone(),
        separator: separator.clone(),
        predicate: Box::new(lower_expr(predicate, &inner_allowed, ctx)?),
    })
}

fn lower_quantify_pattern_expr(
    ast: &ExprAst,
    allowed: &BTreeSet<String>,
    ctx: &LowerCtx<'_>,
) -> Result<WhereExpr, LowerError> {
    let ExprAst::QuantifyPattern {
        kind,
        var,
        target,
        target_span,
        pattern,
        pattern_span,
        predicate,
    } = ast
    else {
        unreachable!("called only for QuantifyPattern");
    };

    check_capture_allowed(target, *target_span, allowed)?;
    let captures = super::pattern::validate_guaranteed_captures(pattern, *pattern_span)?;
    let sub = lower_subpattern(pattern, ctx)?;
    let mut inner_allowed = allowed.clone();

    inner_allowed.insert(var.clone());

    for cap in captures {
        inner_allowed.insert(format!("{var}.{cap}"));
    }

    Ok(WhereExpr::QuantifyPattern {
        kind: *kind,
        var: var.clone(),
        target: target.clone(),
        steps: sub.steps,
        tokens: sub.tokens,
        patterns: sub.patterns,
        predicate: Box::new(lower_expr(predicate, &inner_allowed, ctx)?),
    })
}

fn lower_resolve_expr(ast: &ExprAst, allowed: &BTreeSet<String>, ctx: &LowerCtx<'_>) -> Result<WhereExpr, LowerError> {
    let ExprAst::Resolve {
        text,
        target,
        key,
        value,
        open,
        close,
    } = ast
    else {
        unreachable!("called only for Resolve");
    };

    let open_str = resolve_delimiter(open.as_ref(), "{")?;
    let close_str = resolve_delimiter(close.as_ref(), "}")?;

    Ok(WhereExpr::Resolve {
        text: Box::new(lower_expr(text, allowed, ctx)?),
        query: ResolveQuery {
            source: target.source_name.clone(),
            fact: target.fact_name.clone(),
            key: key.value.clone(),
            key_span: key.span,
            value: value.value.clone(),
            value_span: value.span,
            open: open_str,
            close: close_str,
            span: target.span,
        },
    })
}

fn resolve_delimiter(delimiter: Option<&LiteralAst>, default: &str) -> Result<String, LowerError> {
    match delimiter {
        Some(lit) if lit.value.is_empty() => Err(LowerError::new("resolve requires a non-empty delimiter", lit.span)),
        Some(lit) => Ok(lit.value.clone()),
        None => Ok(default.to_string()),
    }
}

fn lower_cross_fact_query(query: &CrossFactQueryAst, allowed: &BTreeSet<String>) -> Result<CrossFactQuery, LowerError> {
    let mut on = Vec::with_capacity(query.on.len());

    for pair in &query.on {
        if !allowed.contains(&pair.left.value) {
            return Err(LowerError::new(
                format!("unknown field '{}' in cross-fact join key", pair.left.value),
                pair.left.span,
            ));
        }

        on.push(DerivedKeyPair {
            left: pair.left.value.clone(),
            right: pair.right.value.clone(),
        });
    }

    Ok(CrossFactQuery {
        relation: query.relation,
        source: query.target.source_name.clone(),
        fact: query.target.fact_name.clone(),
        on,
        span: query.target.span,
    })
}

pub(super) fn expr_has_cross_fact(expr: &ExprAst) -> bool {
    match expr {
        ExprAst::ExistsFact { .. }
        | ExprAst::CountFact { .. }
        | ExprAst::SumFact { .. }
        | ExprAst::LookupFact { .. }
        | ExprAst::Resolve { .. } => true,
        ExprAst::Not(inner) => expr_has_cross_fact(inner),
        ExprAst::Compare { left, right, .. }
        | ExprAst::And(left, right)
        | ExprAst::Or(left, right)
        | ExprAst::Concat(left, right)
        | ExprAst::Sub(left, right) => expr_has_cross_fact(left) || expr_has_cross_fact(right),
        ExprAst::In { value, items, .. } => expr_has_cross_fact(value) || items.iter().any(expr_has_cross_fact),
        ExprAst::Call { receiver, args, .. } => expr_has_cross_fact(receiver) || args.iter().any(expr_has_cross_fact),
        ExprAst::CallDefine { args, .. } => args.iter().any(expr_has_cross_fact),
        ExprAst::Quantify { predicate, .. } | ExprAst::QuantifyPattern { predicate, .. } => {
            expr_has_cross_fact(predicate)
        }
        ExprAst::Item { index, .. } => expr_has_cross_fact(index),
        ExprAst::String(_)
        | ExprAst::Int(_)
        | ExprAst::Bool(_)
        | ExprAst::Capture { .. }
        | ExprAst::Contains { .. }
        | ExprAst::Count { .. }
        | ExprAst::GroupCount { .. }
        | ExprAst::GroupSum { .. }
        | ExprAst::ItemCount { .. }
        | ExprAst::HasComment { .. }
        | ExprAst::Format { .. } => false,
    }
}

pub(super) fn expr_reads_any(expr: &ExprAst, names: &BTreeSet<String>) -> bool {
    if names.is_empty() {
        return false;
    }

    match expr {
        ExprAst::Capture { name, .. } => names.contains(name),
        ExprAst::Not(inner) => expr_reads_any(inner, names),
        ExprAst::Compare { left, right, .. }
        | ExprAst::And(left, right)
        | ExprAst::Or(left, right)
        | ExprAst::Concat(left, right)
        | ExprAst::Sub(left, right) => expr_reads_any(left, names) || expr_reads_any(right, names),
        ExprAst::In { value, items, .. } => {
            expr_reads_any(value, names) || items.iter().any(|item| expr_reads_any(item, names))
        }
        ExprAst::Call { receiver, args, .. } => {
            expr_reads_any(receiver, names) || args.iter().any(|arg| expr_reads_any(arg, names))
        }
        ExprAst::CallDefine { args, .. } => args.iter().any(|arg| expr_reads_any(arg, names)),
        ExprAst::Quantify { predicate, .. } | ExprAst::QuantifyPattern { predicate, .. } => {
            expr_reads_any(predicate, names)
        }
        ExprAst::Item { index, .. } => expr_reads_any(index, names),
        ExprAst::Format { template } => super::super::template::extract_placeholder_names(&template.value)
            .iter()
            .any(|name| names.contains(name)),
        ExprAst::Resolve { text, .. } => expr_reads_any(text, names),
        _ => false,
    }
}

pub(crate) fn reject_cross_fact_ops(expr: &ExprAst, context: &str) -> Result<(), LowerError> {
    match expr {
        ExprAst::ExistsFact { query }
        | ExprAst::CountFact { query }
        | ExprAst::SumFact { query, .. }
        | ExprAst::LookupFact { query, .. } => Err(cross_fact_disallowed(context, query.target.span)),
        ExprAst::Resolve { target, .. } => Err(cross_fact_disallowed(context, target.span)),
        ExprAst::Not(inner) => reject_cross_fact_ops(inner, context),
        ExprAst::Compare { left, right, .. }
        | ExprAst::And(left, right)
        | ExprAst::Or(left, right)
        | ExprAst::Concat(left, right)
        | ExprAst::Sub(left, right) => {
            reject_cross_fact_ops(left, context)?;

            reject_cross_fact_ops(right, context)
        }
        ExprAst::In { value, items, .. } => {
            reject_cross_fact_ops(value, context)?;

            reject_cross_fact_all(items, context)
        }
        ExprAst::Call { receiver, args, .. } => {
            reject_cross_fact_ops(receiver, context)?;

            reject_cross_fact_all(args, context)
        }
        ExprAst::CallDefine { args, .. } => reject_cross_fact_all(args, context),
        ExprAst::Quantify { predicate, .. } | ExprAst::QuantifyPattern { predicate, .. } => {
            reject_cross_fact_ops(predicate, context)
        }
        ExprAst::Item { index, .. } => reject_cross_fact_ops(index, context),
        _ => Ok(()),
    }
}

fn cross_fact_disallowed(context: &str, span: Span) -> LowerError {
    LowerError::new(format!("cross-fact expressions cannot be used in {context}"), span)
}

fn reject_cross_fact_all(exprs: &[ExprAst], context: &str) -> Result<(), LowerError> {
    for expr in exprs {
        reject_cross_fact_ops(expr, context)?;
    }

    Ok(())
}

fn check_capture_allowed(name: &str, span: Span, allowed: &BTreeSet<String>) -> Result<(), LowerError> {
    if allowed.contains(name) {
        return Ok(());
    }

    Err(LowerError::new(
        format!("unknown capture '{name}' in where clause"),
        span,
    ))
}

fn check_non_empty_separator(separator: &str, span: Span) -> Result<(), LowerError> {
    if !separator.is_empty() {
        return Ok(());
    }

    Err(LowerError::new("separator must not be empty", span))
}
