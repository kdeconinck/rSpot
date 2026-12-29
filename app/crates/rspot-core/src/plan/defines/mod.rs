// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Hygienic expansion and expansion recording for top-level `define` declarations.
#[cfg(test)]
mod tests;
mod validate;

use std::collections::{BTreeMap, BTreeSet};

use super::expr_fmt::format_expr_ast;
use super::{ErrorOrigin, LocatedLowerError, LowerError};
use crate::{
    DefineDeclAst, DeriveRuleAst, ExprAst, GroupRuleAst, JoinExemptionAst, JoinRuleAst, QueryRuleAst, SourceAst, Span,
};

use validate::{BodyCheckCtx, compile_single_define, reject_cycles, validate_body};

/// Records one expression site where `define` call(s) were expanded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefineExpansion {
    /// Owner kind (`fact`, `forbid`, `fact_rule`, `derive`, `join`, `group`, or `query`).
    pub kind: String,

    /// Owning declaration key (e.g. `Component`, `R1`, `Flow.Reach`, `J`, `G`, `Q`).
    pub owner: String,

    /// Optional owning source name for source-local declarations.
    pub source: Option<String>,

    /// Optional computed field name for fact/derive computed fields.
    pub field: Option<String>,

    /// Expression as written, containing `define` call(s).
    pub original: String,

    /// Expanded expression after substituting all `define` calls.
    pub expanded: String,
}

/// Collects every expression site across a suite where a `define` call was expanded.
pub fn collect_define_expansions(
    sources: &[&SourceAst],
    derives: &[DeriveRuleAst],
    joins: &[JoinRuleAst],
    groups: &[GroupRuleAst],
    queries: &[QueryRuleAst],
    defines: &DefineEnv,
) -> Vec<DefineExpansion> {
    if defines.is_empty() {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut record = |kind: &str, source: Option<&str>, owner: &str, field: Option<&str>, expr: &ExprAst| {
        if !expr_has_define_call(expr) {
            return;
        }
        let Ok(expanded) = defines.expand_expr(expr) else {
            return;
        };
        out.push(DefineExpansion {
            kind: kind.to_string(),
            owner: owner.to_string(),
            source: source.map(str::to_string),
            field: field.map(str::to_string),
            original: format_expr_ast(expr),
            expanded: format_expr_ast(&expanded),
        });
    };

    for source in sources {
        for fact in &source.fact_decls {
            for field in &fact.computed {
                record("fact", Some(&source.name), &fact.name, Some(&field.name), &field.expr);
            }
        }
        for rule in &source.rules {
            if let Some(filter) = &rule.filter {
                record("forbid", Some(&source.name), &rule.id, None, filter);
            }
        }
        for rule in &source.fact_rules {
            if let Some(filter) = &rule.filter {
                record("fact_rule", Some(&source.name), &rule.id, None, filter);
            }
        }
    }
    for rule in derives {
        let owner = format!("{}.{}", rule.output.source_name, rule.output.fact_name);
        if let Some(filter) = &rule.filter {
            record("derive", None, &owner, None, filter);
        }
        for field in &rule.computed {
            record("derive", None, &owner, Some(&field.name), &field.expr);
        }
    }
    for rule in joins {
        for exemption in &rule.exemptions {
            if let JoinExemptionAst::Condition(expr) = exemption {
                record("join", None, &rule.id, None, expr);
            }
        }
    }
    for rule in groups {
        record("group", None, &rule.id, None, &rule.filter);
    }
    for rule in queries {
        if let Some(filter) = &rule.filter {
            record("query", None, &rule.id, None, filter);
        }
    }

    out
}

fn expr_has_define_call(expr: &ExprAst) -> bool {
    match expr {
        ExprAst::CallDefine { .. } => true,
        ExprAst::Not(inner) => expr_has_define_call(inner),
        ExprAst::Compare { left, right, .. }
        | ExprAst::And(left, right)
        | ExprAst::Or(left, right)
        | ExprAst::Concat(left, right)
        | ExprAst::Sub(left, right) => expr_has_define_call(left) || expr_has_define_call(right),
        ExprAst::In { value, items, .. } => expr_has_define_call(value) || items.iter().any(expr_has_define_call),
        ExprAst::Call { receiver, args, .. } => expr_has_define_call(receiver) || args.iter().any(expr_has_define_call),
        ExprAst::Quantify { predicate, .. } => expr_has_define_call(predicate),
        ExprAst::Item { index, .. } => expr_has_define_call(index),
        ExprAst::Resolve { text, .. } => expr_has_define_call(text),
        ExprAst::String(_)
        | ExprAst::Int(_)
        | ExprAst::Bool(_)
        | ExprAst::Capture { .. }
        | ExprAst::Contains { .. }
        | ExprAst::Count { .. }
        | ExprAst::GroupCount { .. }
        | ExprAst::GroupSum { .. }
        | ExprAst::ItemCount { .. }
        | ExprAst::ExistsFact { .. }
        | ExprAst::CountFact { .. }
        | ExprAst::SumFact { .. }
        | ExprAst::LookupFact { .. }
        | ExprAst::Format { .. } => false,
    }
}

/// Validated `define` declaration stored inside a [`DefineEnv`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledDefine {
    /// Declared name of the helper.
    pub name: String,

    /// Formal parameter names in declaration order.
    pub params: Vec<String>,

    /// Validated body expression (may call other definitions in the same environment).
    pub body: ExprAst,
}

/// Global table of validated `define` declarations used to expand calls before evaluation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DefineEnv {
    defs: Vec<CompiledDefine>,
    index: BTreeMap<String, usize>,
}

impl DefineEnv {
    /// Returns an empty definition environment.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Returns `true` when no `define` declarations are registered.
    pub fn is_empty(&self) -> bool {
        self.defs.is_empty()
    }

    /// Returns all validated definitions in declaration order.
    pub fn defs(&self) -> &[CompiledDefine] {
        &self.defs
    }

    /// Validates all `define` declarations globally (order-independent) and rejects cycles.
    pub fn compile(decls: &[DefineDeclAst]) -> Result<Self, LocatedLowerError> {
        let mut defs = Vec::with_capacity(decls.len());
        let mut index = BTreeMap::new();

        for (idx, decl) in decls.iter().enumerate() {
            let compiled = compile_single_define(decl, &index)
                .map_err(|err| LocatedLowerError::new(ErrorOrigin::Define(idx), err))?;
            index.insert(compiled.name.clone(), idx);
            defs.push(compiled);
        }

        for (idx, def) in defs.iter().enumerate() {
            let params: BTreeSet<&str> = def.params.iter().map(String::as_str).collect();
            let ctx = BodyCheckCtx {
                def_name: &def.name,
                params: &params,
                defs: &defs,
                index: &index,
            };
            validate_body(&def.body, &ctx).map_err(|err| LocatedLowerError::new(ErrorOrigin::Define(idx), err))?;
        }

        reject_cycles(&defs, &index)?;

        Ok(Self { defs, index })
    }

    /// Expands all calls to definitions inside `expr`, preserving caller argument spans.
    pub fn expand_expr(&self, expr: &ExprAst) -> Result<ExprAst, LowerError> {
        let bindings = BTreeMap::new();
        self.expand_with(expr, &bindings)
    }

    fn expand_with(&self, expr: &ExprAst, bindings: &BTreeMap<String, ExprAst>) -> Result<ExprAst, LowerError> {
        match expr {
            ExprAst::String(_) | ExprAst::Int(_) | ExprAst::Bool(_) | ExprAst::Format { .. } => Ok(expr.clone()),
            ExprAst::Capture { name, .. } => Ok(bindings.get(name).cloned().unwrap_or_else(|| expr.clone())),
            ExprAst::Not(inner) => Ok(ExprAst::Not(Box::new(self.expand_with(inner, bindings)?))),
            ExprAst::Compare { op, left, right } => Ok(ExprAst::Compare {
                op: *op,
                left: Box::new(self.expand_with(left, bindings)?),
                right: Box::new(self.expand_with(right, bindings)?),
            }),
            ExprAst::In { value, items, negated } => Ok(ExprAst::In {
                value: Box::new(self.expand_with(value, bindings)?),
                items: items
                    .iter()
                    .map(|item| self.expand_with(item, bindings))
                    .collect::<Result<Vec<_>, _>>()?,
                negated: *negated,
            }),
            ExprAst::And(left, right) => Ok(ExprAst::And(
                Box::new(self.expand_with(left, bindings)?),
                Box::new(self.expand_with(right, bindings)?),
            )),
            ExprAst::Or(left, right) => Ok(ExprAst::Or(
                Box::new(self.expand_with(left, bindings)?),
                Box::new(self.expand_with(right, bindings)?),
            )),
            ExprAst::Concat(left, right) => Ok(ExprAst::Concat(
                Box::new(self.expand_with(left, bindings)?),
                Box::new(self.expand_with(right, bindings)?),
            )),
            ExprAst::Sub(left, right) => Ok(ExprAst::Sub(
                Box::new(self.expand_with(left, bindings)?),
                Box::new(self.expand_with(right, bindings)?),
            )),
            ExprAst::Call {
                receiver,
                method,
                args,
                span,
            } => Ok(ExprAst::Call {
                receiver: Box::new(self.expand_with(receiver, bindings)?),
                method: *method,
                args: args
                    .iter()
                    .map(|arg| self.expand_with(arg, bindings))
                    .collect::<Result<Vec<_>, _>>()?,
                span: *span,
            }),
            ExprAst::Quantify {
                kind,
                var,
                target,
                target_span,
                separator,
                separator_span,
                predicate,
            } => {
                // Shadow outer bindings if the quantifier loop variable has the same name.
                let mut inner_bindings = bindings.clone();
                inner_bindings.remove(var);
                Ok(ExprAst::Quantify {
                    kind: *kind,
                    var: var.clone(),
                    target: target.clone(),
                    target_span: *target_span,
                    separator: separator.clone(),
                    separator_span: *separator_span,
                    predicate: Box::new(self.expand_with(predicate, &inner_bindings)?),
                })
            }
            ExprAst::Item {
                target,
                target_span,
                separator,
                separator_span,
                index,
            } => Ok(ExprAst::Item {
                target: target.clone(),
                target_span: *target_span,
                separator: separator.clone(),
                separator_span: *separator_span,
                index: Box::new(self.expand_with(index, bindings)?),
            }),
            ExprAst::Resolve {
                text,
                target,
                key,
                value,
                open,
                close,
            } => Ok(ExprAst::Resolve {
                text: Box::new(self.expand_with(text, bindings)?),
                target: target.clone(),
                key: key.clone(),
                value: value.clone(),
                open: open.clone(),
                close: close.clone(),
            }),
            ExprAst::Contains { .. }
            | ExprAst::Count { .. }
            | ExprAst::GroupCount { .. }
            | ExprAst::GroupSum { .. }
            | ExprAst::ItemCount { .. }
            | ExprAst::ExistsFact { .. }
            | ExprAst::CountFact { .. }
            | ExprAst::SumFact { .. }
            | ExprAst::LookupFact { .. } => Ok(expr.clone()),
            ExprAst::CallDefine { name, span, args } => {
                let def = self.lookup_call(name, *span, args.len())?;
                // Expand arguments in the caller's environment first so parameters cannot capture caller names.
                let mut inner_bindings = BTreeMap::new();
                for (param, arg) in def.params.iter().zip(args.iter()) {
                    inner_bindings.insert(param.clone(), self.expand_with(arg, bindings)?);
                }
                self.expand_with(&def.body, &inner_bindings)
            }
        }
    }

    fn lookup_call(&self, name: &str, span: Span, arg_count: usize) -> Result<&CompiledDefine, LowerError> {
        let Some(&idx) = self.index.get(name) else {
            return Err(LowerError::new(format!("unknown definition '{name}'"), span));
        };
        let def = &self.defs[idx];
        if arg_count != def.params.len() {
            return Err(LowerError::new(
                format!(
                    "definition '{}' expects {} argument(s), got {arg_count}",
                    def.name,
                    def.params.len()
                ),
                span,
            ));
        }
        Ok(def)
    }
}
