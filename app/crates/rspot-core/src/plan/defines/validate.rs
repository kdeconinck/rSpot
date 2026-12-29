// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Validation and cycle detection for top-level `define` declarations.
use std::collections::{BTreeMap, BTreeSet};

use super::super::{ErrorOrigin, LocatedLowerError, LowerError};
use super::CompiledDefine;
use crate::{DefineDeclAst, ExprAst, Span};

/// Built-in callable expression functions that cannot be shadowed by `define`.
const BUILTIN_FUNCTIONS: [&str; 7] = ["count", "sum", "lookup", "format", "resolve", "item", "item_count"];

/// Reserved expression keywords and literals that cannot be used as `define` names or parameters.
const RESERVED_NAMES: [&str; 8] = ["exists", "all", "any", "none", "in", "not", "true", "false"];

pub(super) fn compile_single_define(
    decl: &DefineDeclAst,
    index: &BTreeMap<String, usize>,
) -> Result<CompiledDefine, LowerError> {
    if BUILTIN_FUNCTIONS.contains(&decl.name.as_str()) {
        return Err(LowerError::new(
            format!(
                "definition name '{}' conflicts with built-in function '{}'",
                decl.name, decl.name
            ),
            decl.name_span,
        ));
    }
    if RESERVED_NAMES.contains(&decl.name.as_str()) {
        return Err(LowerError::new(
            format!("definition name '{}' is reserved", decl.name),
            decl.name_span,
        ));
    }
    if index.contains_key(&decl.name) {
        return Err(LowerError::new(
            format!("duplicate definition '{}'", decl.name),
            decl.name_span,
        ));
    }

    let params = validate_define_params(&decl.name, &decl.params)?;
    Ok(CompiledDefine {
        name: decl.name.clone(),
        params,
        body: decl.body.clone(),
    })
}

fn validate_define_params(def_name: &str, raw_params: &[crate::LiteralAst]) -> Result<Vec<String>, LowerError> {
    let mut seen_params = BTreeSet::new();
    let mut params = Vec::with_capacity(raw_params.len());

    for param in raw_params {
        if RESERVED_NAMES.contains(&param.value.as_str()) {
            return Err(LowerError::new(
                format!(
                    "parameter name '{}' in definition '{def_name}' is reserved",
                    param.value
                ),
                param.span,
            ));
        }
        if !seen_params.insert(param.value.as_str()) {
            return Err(LowerError::new(
                format!("duplicate parameter '{}' in definition '{def_name}'", param.value),
                param.span,
            ));
        }
        params.push(param.value.clone());
    }

    Ok(params)
}

pub(super) struct BodyCheckCtx<'a> {
    pub(super) def_name: &'a str,
    pub(super) params: &'a BTreeSet<&'a str>,
    pub(super) defs: &'a [CompiledDefine],
    pub(super) index: &'a BTreeMap<String, usize>,
}

pub(super) fn validate_body(expr: &ExprAst, ctx: &BodyCheckCtx<'_>) -> Result<(), LowerError> {
    match expr {
        ExprAst::String(_) | ExprAst::Int(_) | ExprAst::Bool(_) => Ok(()),
        ExprAst::Capture { name, span } => {
            if ctx.params.contains(name.as_str()) {
                Ok(())
            } else {
                Err(LowerError::new(
                    format!("unknown name '{name}' in definition '{}'", ctx.def_name),
                    *span,
                ))
            }
        }
        ExprAst::Not(inner) => validate_body(inner, ctx),
        ExprAst::Compare { left, right, .. }
        | ExprAst::And(left, right)
        | ExprAst::Or(left, right)
        | ExprAst::Concat(left, right)
        | ExprAst::Sub(left, right) => {
            validate_body(left, ctx)?;
            validate_body(right, ctx)
        }
        ExprAst::In { value, items, .. } => {
            validate_body(value, ctx)?;
            for item in items {
                validate_body(item, ctx)?;
            }
            Ok(())
        }
        ExprAst::Call { receiver, args, .. } => {
            validate_body(receiver, ctx)?;
            for arg in args {
                validate_body(arg, ctx)?;
            }
            Ok(())
        }
        ExprAst::CallDefine { name, span, args } => validate_define_call(name, *span, args, ctx),
        ExprAst::Contains { target_span, .. } => Err(disallowed_body_op("contains", *target_span)),
        ExprAst::Count { target_span, .. } => Err(disallowed_body_op("count", *target_span)),
        ExprAst::GroupCount { span, .. } => Err(disallowed_body_op("count", *span)),
        ExprAst::GroupSum { span, .. } => Err(disallowed_body_op("sum", *span)),
        ExprAst::Quantify { target_span, .. } => Err(disallowed_body_op("quantifier", *target_span)),
        ExprAst::Item { target_span, .. } => Err(disallowed_body_op("item", *target_span)),
        ExprAst::ItemCount { target_span, .. } => Err(disallowed_body_op("item_count", *target_span)),
        ExprAst::ExistsFact { query }
        | ExprAst::CountFact { query }
        | ExprAst::SumFact { query, .. }
        | ExprAst::LookupFact { query, .. } => Err(disallowed_body_op("cross-fact query", query.target.span)),
        ExprAst::Format { template } => Err(disallowed_body_op("format", template.span)),
        ExprAst::Resolve { target, .. } => Err(disallowed_body_op("resolve", target.span)),
    }
}

fn validate_define_call(name: &str, span: Span, args: &[ExprAst], ctx: &BodyCheckCtx<'_>) -> Result<(), LowerError> {
    let Some(&callee_idx) = ctx.index.get(name) else {
        return Err(LowerError::new(format!("unknown definition '{name}'"), span));
    };
    let callee = &ctx.defs[callee_idx];
    if args.len() != callee.params.len() {
        return Err(LowerError::new(
            format!(
                "definition '{}' expects {} argument(s), got {}",
                callee.name,
                callee.params.len(),
                args.len()
            ),
            span,
        ));
    }
    for arg in args {
        validate_body(arg, ctx)?;
    }

    Ok(())
}

fn disallowed_body_op(kind: &str, span: Span) -> LowerError {
    LowerError::new(
        format!(
            "'{kind}' cannot be used in a 'define' body; only parameters, literals, and other definitions are allowed"
        ),
        span,
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CycleState {
    Unvisited,
    Visiting,
    Done,
}

pub(super) fn reject_cycles(defs: &[CompiledDefine], index: &BTreeMap<String, usize>) -> Result<(), LocatedLowerError> {
    let mut state = vec![CycleState::Unvisited; defs.len()];
    let mut stack = Vec::new();

    for start in 0..defs.len() {
        if state[start] == CycleState::Unvisited {
            visit_cycles(start, defs, index, &mut state, &mut stack)?;
        }
    }

    Ok(())
}

fn visit_cycles(
    current: usize,
    defs: &[CompiledDefine],
    index: &BTreeMap<String, usize>,
    state: &mut [CycleState],
    stack: &mut Vec<usize>,
) -> Result<(), LocatedLowerError> {
    state[current] = CycleState::Visiting;
    stack.push(current);

    let mut calls = Vec::new();
    collect_calls(&defs[current].body, index, &mut calls);

    for (callee, span) in calls {
        match state[callee] {
            CycleState::Visiting => {
                let start = stack.iter().position(|&id| id == callee).unwrap_or(0);
                let chain = stack[start..]
                    .iter()
                    .chain(std::iter::once(&callee))
                    .map(|&id| defs[id].name.as_str())
                    .collect::<Vec<_>>()
                    .join(" -> ");
                return Err(LocatedLowerError::new(
                    ErrorOrigin::Define(current),
                    LowerError::new(format!("recursive definition cycle: {chain}"), span),
                ));
            }
            CycleState::Unvisited => visit_cycles(callee, defs, index, state, stack)?,
            CycleState::Done => {}
        }
    }

    stack.pop();
    state[current] = CycleState::Done;
    Ok(())
}

fn collect_calls(expr: &ExprAst, index: &BTreeMap<String, usize>, out: &mut Vec<(usize, Span)>) {
    match expr {
        ExprAst::CallDefine { name, span, args } => {
            if let Some(&idx) = index.get(name) {
                out.push((idx, *span));
            }
            for arg in args {
                collect_calls(arg, index, out);
            }
        }
        ExprAst::Not(inner) => collect_calls(inner, index, out),
        ExprAst::Compare { left, right, .. }
        | ExprAst::And(left, right)
        | ExprAst::Or(left, right)
        | ExprAst::Concat(left, right)
        | ExprAst::Sub(left, right) => {
            collect_calls(left, index, out);
            collect_calls(right, index, out);
        }
        ExprAst::In { value, items, .. } => {
            collect_calls(value, index, out);
            for item in items {
                collect_calls(item, index, out);
            }
        }
        ExprAst::Call { receiver, args, .. } => {
            collect_calls(receiver, index, out);
            for arg in args {
                collect_calls(arg, index, out);
            }
        }
        ExprAst::String(_)
        | ExprAst::Int(_)
        | ExprAst::Bool(_)
        | ExprAst::Capture { .. }
        | ExprAst::Contains { .. }
        | ExprAst::Count { .. }
        | ExprAst::GroupCount { .. }
        | ExprAst::GroupSum { .. }
        | ExprAst::Quantify { .. }
        | ExprAst::Item { .. }
        | ExprAst::ItemCount { .. }
        | ExprAst::ExistsFact { .. }
        | ExprAst::CountFact { .. }
        | ExprAst::SumFact { .. }
        | ExprAst::LookupFact { .. }
        | ExprAst::Format { .. }
        | ExprAst::Resolve { .. } => {}
    }
}
