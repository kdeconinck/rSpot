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

    let mut recorder = ExpansionRecorder {
        defines,
        out: Vec::new(),
    };

    for source in sources {
        recorder.record_source(source);
    }

    for rule in derives {
        recorder.record_derive(rule);
    }

    for rule in joins {
        recorder.record_join(rule);
    }

    for rule in groups {
        recorder.record("group", None, &rule.id, None, &rule.filter);
    }

    for rule in queries {
        if let Some(filter) = &rule.filter {
            recorder.record("query", None, &rule.id, None, filter);
        }
    }

    recorder.out
}

struct ExpansionRecorder<'a> {
    defines: &'a DefineEnv,
    out: Vec<DefineExpansion>,
}

impl ExpansionRecorder<'_> {
    fn record(&mut self, kind: &str, source: Option<&str>, owner: &str, field: Option<&str>, expr: &ExprAst) {
        if !expr_has_define_call(expr) {
            return;
        }

        let Ok(expanded) = self.defines.expand_expr(expr) else {
            return;
        };

        self.out.push(DefineExpansion {
            kind: kind.to_string(),
            owner: owner.to_string(),
            source: source.map(str::to_string),
            field: field.map(str::to_string),
            original: format_expr_ast(expr),
            expanded: format_expr_ast(&expanded),
        });
    }

    fn record_source(&mut self, source: &SourceAst) {
        for fact in &source.fact_decls {
            for field in &fact.computed {
                self.record("fact", Some(&source.name), &fact.name, Some(&field.name), &field.expr);
            }
        }

        for rule in &source.rules {
            if let Some(filter) = &rule.filter {
                self.record("forbid", Some(&source.name), &rule.id, None, filter);
            }
        }

        for rule in &source.fact_rules {
            if let Some(filter) = &rule.filter {
                self.record("fact_rule", Some(&source.name), &rule.id, None, filter);
            }
        }
    }

    fn record_derive(&mut self, rule: &DeriveRuleAst) {
        let owner = format!("{}.{}", rule.output.source_name, rule.output.fact_name);

        if let Some(filter) = &rule.filter {
            self.record("derive", None, &owner, None, filter);
        }

        for field in &rule.computed {
            self.record("derive", None, &owner, Some(&field.name), &field.expr);
        }
    }

    fn record_join(&mut self, rule: &JoinRuleAst) {
        for exemption in &rule.exemptions {
            if let JoinExemptionAst::Condition(expr) = exemption {
                self.record("join", None, &rule.id, None, expr);
            }
        }
    }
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
        ExprAst::Quantify { predicate, .. } | ExprAst::QuantifyPattern { predicate, .. } => {
            expr_has_define_call(predicate)
        }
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
        | ExprAst::HasComment { .. }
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
            ExprAst::Capture { name, .. } => Ok(bindings.get(name).cloned().unwrap_or_else(|| expr.clone())),
            ExprAst::Not(inner) => Ok(ExprAst::Not(Box::new(self.expand_with(inner, bindings)?))),
            ExprAst::Compare { op, left, right } => self.expand_compare(*op, left, right, bindings),
            ExprAst::In { value, items, negated } => self.expand_in(value, items, *negated, bindings),
            ExprAst::And(left, right) => self.expand_pair(left, right, bindings, ExprAst::And),
            ExprAst::Or(left, right) => self.expand_pair(left, right, bindings, ExprAst::Or),
            ExprAst::Concat(left, right) => self.expand_pair(left, right, bindings, ExprAst::Concat),
            ExprAst::Sub(left, right) => self.expand_pair(left, right, bindings, ExprAst::Sub),
            ExprAst::Call {
                receiver,
                method,
                args,
                span,
            } => self.expand_call(receiver, *method, args, *span, bindings),
            ExprAst::Quantify { .. }
            | ExprAst::QuantifyPattern { .. }
            | ExprAst::Item { .. }
            | ExprAst::Resolve { .. } => self.expand_structured(expr, bindings),
            ExprAst::CallDefine { name, span, args } => self.expand_call_define(name, *span, args, bindings),
            _ => Ok(expr.clone()),
        }
    }

    fn expand_compare(
        &self,
        op: crate::CmpOp,
        left: &ExprAst,
        right: &ExprAst,
        bindings: &BTreeMap<String, ExprAst>,
    ) -> Result<ExprAst, LowerError> {
        Ok(ExprAst::Compare {
            op,
            left: Box::new(self.expand_with(left, bindings)?),
            right: Box::new(self.expand_with(right, bindings)?),
        })
    }

    fn expand_pair(
        &self,
        left: &ExprAst,
        right: &ExprAst,
        bindings: &BTreeMap<String, ExprAst>,
        build: fn(Box<ExprAst>, Box<ExprAst>) -> ExprAst,
    ) -> Result<ExprAst, LowerError> {
        Ok(build(
            Box::new(self.expand_with(left, bindings)?),
            Box::new(self.expand_with(right, bindings)?),
        ))
    }

    fn expand_in(
        &self,
        value: &ExprAst,
        items: &[ExprAst],
        negated: bool,
        bindings: &BTreeMap<String, ExprAst>,
    ) -> Result<ExprAst, LowerError> {
        Ok(ExprAst::In {
            value: Box::new(self.expand_with(value, bindings)?),
            items: self.expand_slice(items, bindings)?,
            negated,
        })
    }

    fn expand_call(
        &self,
        receiver: &ExprAst,
        method: crate::StringMethod,
        args: &[ExprAst],
        span: Span,
        bindings: &BTreeMap<String, ExprAst>,
    ) -> Result<ExprAst, LowerError> {
        Ok(ExprAst::Call {
            receiver: Box::new(self.expand_with(receiver, bindings)?),
            method,
            args: self.expand_slice(args, bindings)?,
            span,
        })
    }

    fn expand_slice(
        &self,
        items: &[ExprAst],
        bindings: &BTreeMap<String, ExprAst>,
    ) -> Result<Vec<ExprAst>, LowerError> {
        items.iter().map(|item| self.expand_with(item, bindings)).collect()
    }

    fn expand_structured(&self, expr: &ExprAst, bindings: &BTreeMap<String, ExprAst>) -> Result<ExprAst, LowerError> {
        match expr {
            ExprAst::Quantify { .. } => self.expand_quantify(expr, bindings),
            ExprAst::QuantifyPattern { .. } => self.expand_quantify_pattern(expr, bindings),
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
            _ => unreachable!("called only for Quantify, Item, or Resolve"),
        }
    }

    fn expand_quantify(&self, expr: &ExprAst, bindings: &BTreeMap<String, ExprAst>) -> Result<ExprAst, LowerError> {
        let ExprAst::Quantify {
            kind,
            var,
            target,
            target_span,
            separator,
            separator_span,
            predicate,
        } = expr
        else {
            unreachable!("called only for Quantify");
        };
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

    fn expand_quantify_pattern(
        &self,
        expr: &ExprAst,
        bindings: &BTreeMap<String, ExprAst>,
    ) -> Result<ExprAst, LowerError> {
        let ExprAst::QuantifyPattern {
            kind,
            var,
            target,
            target_span,
            pattern,
            pattern_span,
            predicate,
        } = expr
        else {
            unreachable!("called only for QuantifyPattern");
        };

        let mut inner_bindings = bindings.clone();
        let cap_prefix = format!("{var}.");

        inner_bindings.remove(var);
        inner_bindings.retain(|key, _| !key.starts_with(&cap_prefix));

        Ok(ExprAst::QuantifyPattern {
            kind: *kind,
            var: var.clone(),
            target: target.clone(),
            target_span: *target_span,
            pattern: pattern.clone(),
            pattern_span: *pattern_span,
            predicate: Box::new(self.expand_with(predicate, &inner_bindings)?),
        })
    }

    fn expand_call_define(
        &self,
        name: &str,
        span: Span,
        args: &[ExprAst],
        bindings: &BTreeMap<String, ExprAst>,
    ) -> Result<ExprAst, LowerError> {
        let def = self.lookup_call(name, span, args.len())?;
        // Expand arguments in the caller's environment first so parameters cannot capture caller names.
        let mut inner_bindings = BTreeMap::new();

        for (param, arg) in def.params.iter().zip(args.iter()) {
            inner_bindings.insert(param.clone(), self.expand_with(arg, bindings)?);
        }

        self.expand_with(&def.body, &inner_bindings)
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
