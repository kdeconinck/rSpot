// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Validation and hygienic expansion of top-level `define` named expressions.
use std::collections::{BTreeMap, BTreeSet};

use super::expr_fmt::format_expr_ast;
use super::{ErrorOrigin, LocatedLowerError, LowerError};
use crate::{
    DefineDeclAst, DeriveRuleAst, ExprAst, GroupRuleAst, JoinExemptionAst, JoinRuleAst, QueryRuleAst, SourceAst, Span,
};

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

/// Built-in callable expression functions that cannot be shadowed by `define`.
const BUILTIN_FUNCTIONS: [&str; 7] = ["count", "sum", "lookup", "format", "resolve", "item", "item_count"];

/// Reserved expression keywords and literals that cannot be used as `define` names or parameters.
const RESERVED_NAMES: [&str; 8] = ["exists", "all", "any", "none", "in", "not", "true", "false"];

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
            if BUILTIN_FUNCTIONS.contains(&decl.name.as_str()) {
                return Err(LocatedLowerError::new(
                    ErrorOrigin::Define(idx),
                    LowerError::new(
                        format!(
                            "definition name '{}' conflicts with built-in function '{}'",
                            decl.name, decl.name
                        ),
                        decl.name_span,
                    ),
                ));
            }
            if RESERVED_NAMES.contains(&decl.name.as_str()) {
                return Err(LocatedLowerError::new(
                    ErrorOrigin::Define(idx),
                    LowerError::new(format!("definition name '{}' is reserved", decl.name), decl.name_span),
                ));
            }
            if index.contains_key(&decl.name) {
                return Err(LocatedLowerError::new(
                    ErrorOrigin::Define(idx),
                    LowerError::new(format!("duplicate definition '{}'", decl.name), decl.name_span),
                ));
            }

            let mut seen_params = BTreeSet::new();
            let mut params = Vec::with_capacity(decl.params.len());
            for param in &decl.params {
                if RESERVED_NAMES.contains(&param.value.as_str()) {
                    return Err(LocatedLowerError::new(
                        ErrorOrigin::Define(idx),
                        LowerError::new(
                            format!(
                                "parameter name '{}' in definition '{}' is reserved",
                                param.value, decl.name
                            ),
                            param.span,
                        ),
                    ));
                }
                if !seen_params.insert(param.value.as_str()) {
                    return Err(LocatedLowerError::new(
                        ErrorOrigin::Define(idx),
                        LowerError::new(
                            format!("duplicate parameter '{}' in definition '{}'", param.value, decl.name),
                            param.span,
                        ),
                    ));
                }
                params.push(param.value.clone());
            }

            index.insert(decl.name.clone(), idx);
            defs.push(CompiledDefine {
                name: decl.name.clone(),
                params,
                body: decl.body.clone(),
            });
        }

        for (idx, def) in defs.iter().enumerate() {
            let params: BTreeSet<&str> = def.params.iter().map(String::as_str).collect();
            validate_body(&def.body, &def.name, &params, &defs, &index)
                .map_err(|err| LocatedLowerError::new(ErrorOrigin::Define(idx), err))?;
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

fn validate_body(
    expr: &ExprAst,
    def_name: &str,
    params: &BTreeSet<&str>,
    defs: &[CompiledDefine],
    index: &BTreeMap<String, usize>,
) -> Result<(), LowerError> {
    match expr {
        ExprAst::String(_) | ExprAst::Int(_) | ExprAst::Bool(_) => Ok(()),
        ExprAst::Capture { name, span } => {
            if params.contains(name.as_str()) {
                Ok(())
            } else {
                Err(LowerError::new(
                    format!("unknown name '{name}' in definition '{def_name}'"),
                    *span,
                ))
            }
        }
        ExprAst::Not(inner) => validate_body(inner, def_name, params, defs, index),
        ExprAst::Compare { left, right, .. }
        | ExprAst::And(left, right)
        | ExprAst::Or(left, right)
        | ExprAst::Concat(left, right)
        | ExprAst::Sub(left, right) => {
            validate_body(left, def_name, params, defs, index)?;
            validate_body(right, def_name, params, defs, index)
        }
        ExprAst::In { value, items, .. } => {
            validate_body(value, def_name, params, defs, index)?;
            for item in items {
                validate_body(item, def_name, params, defs, index)?;
            }
            Ok(())
        }
        ExprAst::Call { receiver, args, .. } => {
            validate_body(receiver, def_name, params, defs, index)?;
            for arg in args {
                validate_body(arg, def_name, params, defs, index)?;
            }
            Ok(())
        }
        ExprAst::CallDefine { name, span, args } => {
            let Some(&callee_idx) = index.get(name) else {
                return Err(LowerError::new(format!("unknown definition '{name}'"), *span));
            };
            let callee = &defs[callee_idx];
            if args.len() != callee.params.len() {
                return Err(LowerError::new(
                    format!(
                        "definition '{}' expects {} argument(s), got {}",
                        callee.name,
                        callee.params.len(),
                        args.len()
                    ),
                    *span,
                ));
            }
            for arg in args {
                validate_body(arg, def_name, params, defs, index)?;
            }
            Ok(())
        }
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

fn reject_cycles(defs: &[CompiledDefine], index: &BTreeMap<String, usize>) -> Result<(), LocatedLowerError> {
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

#[cfg(test)]
mod tests {
    use super::DefineEnv;
    use crate::{ErrorOrigin, ExprAst, Span, parse_definition_file};

    #[test]
    fn compile_forward_reference_and_nested_calls_expands_hygienically() {
        // Arrange.
        let source = r#"
define outer(x) = inner(x + 2)
define inner(x) = x + 1
source s from "*.s" {
  fact F per file {
    out = outer(y)
  }
}
"#;
        let parsed = parse_definition_file(source).unwrap();
        let env = DefineEnv::compile(&parsed.defines).unwrap();
        let call = &parsed.source.unwrap().fact_decls[0].computed[0].expr;

        // Act.
        let expanded = env.expand_expr(call).unwrap();

        // Assert.
        assert!(matches!(
            expanded,
            ExprAst::Concat(ref lhs, ref rhs)
                if matches!(lhs.as_ref(), ExprAst::Concat(a, b)
                    if matches!(a.as_ref(), ExprAst::Capture { name, .. } if name == "y")
                        && matches!(b.as_ref(), ExprAst::Int(2)))
                    && matches!(rhs.as_ref(), ExprAst::Int(1))
        ));
    }

    #[test]
    fn compile_zero_arg_and_repeated_param_expands_all_occurrences() {
        // Arrange.
        let source = r#"
define sep() = "_"
define pair(x) = x + sep() + x
source s from "*.s" {
  fact F per file {
    out = pair(file.name)
  }
}
"#;
        let parsed = parse_definition_file(source).unwrap();
        let env = DefineEnv::compile(&parsed.defines).unwrap();
        let call = &parsed.source.unwrap().fact_decls[0].computed[0].expr;

        // Act.
        let expanded = env.expand_expr(call).unwrap();

        // Assert.
        assert!(matches!(
            expanded,
            ExprAst::Concat(ref lhs, ref rhs)
                if matches!(lhs.as_ref(), ExprAst::Concat(a, b)
                    if matches!(a.as_ref(), ExprAst::Capture { name, .. } if name == "file.name")
                        && matches!(b.as_ref(), ExprAst::String(s) if s == "_"))
                    && matches!(rhs.as_ref(), ExprAst::Capture { name, .. } if name == "file.name")
        ));
    }

    #[test]
    fn compile_duplicate_definition_reports_second_name_span() {
        // Arrange.
        let source = "define f(x) = x\ndefine f(y) = y\n";
        let parsed = parse_definition_file(source).unwrap();

        // Act.
        let err = DefineEnv::compile(&parsed.defines).unwrap_err();

        // Assert.
        assert_eq!(err.origin, ErrorOrigin::Define(1));
        assert_eq!(err.error.message, "duplicate definition 'f'");
        assert_eq!(err.error.span.slice(source), "f");
    }

    #[test]
    fn compile_builtin_function_name_reports_name_span() {
        // Arrange.
        let source = "define count(x) = x\n";
        let parsed = parse_definition_file(source).unwrap();

        // Act.
        let err = DefineEnv::compile(&parsed.defines).unwrap_err();

        // Assert.
        assert_eq!(
            err.error.message,
            "definition name 'count' conflicts with built-in function 'count'"
        );
        assert_eq!(err.error.span.slice(source), "count");
    }

    #[test]
    fn compile_reserved_definition_name_reports_name_span() {
        for name in ["exists", "all", "any", "none", "in", "not", "true", "false"] {
            // Arrange.
            let source = format!("define {name}(x) = x\n");
            let parsed = parse_definition_file(&source).unwrap();

            // Act.
            let err = DefineEnv::compile(&parsed.defines).unwrap_err();

            // Assert.
            assert_eq!(err.error.message, format!("definition name '{name}' is reserved"));
            assert_eq!(err.error.span.slice(&source), name);
        }
    }

    #[test]
    fn compile_reserved_parameter_name_reports_parameter_span() {
        for name in ["exists", "all", "any", "none", "in", "not", "true", "false"] {
            // Arrange.
            let source = format!("define f({name}) = {name}\n");
            let parsed = parse_definition_file(&source).unwrap();

            // Act.
            let err = DefineEnv::compile(&parsed.defines).unwrap_err();

            // Assert.
            assert_eq!(
                err.error.message,
                format!("parameter name '{name}' in definition 'f' is reserved")
            );
            assert_eq!(err.error.span.slice(&source), name);
        }
    }

    #[test]
    fn compile_duplicate_parameter_reports_parameter_span() {
        // Arrange.
        let source = "define f(a, a) = a\n";
        let parsed = parse_definition_file(source).unwrap();

        // Act.
        let err = DefineEnv::compile(&parsed.defines).unwrap_err();

        // Assert.
        assert_eq!(err.error.message, "duplicate parameter 'a' in definition 'f'");
        assert_eq!(err.error.span, Span::new(12, 13));
    }

    #[test]
    fn compile_unknown_name_in_body_reports_identifier_span() {
        // Arrange.
        let source = "define f(x) = missing\n";
        let parsed = parse_definition_file(source).unwrap();

        // Act.
        let err = DefineEnv::compile(&parsed.defines).unwrap_err();

        // Assert.
        assert_eq!(err.error.message, "unknown name 'missing' in definition 'f'");
        assert_eq!(err.error.span.slice(source), "missing");
    }

    #[test]
    fn compile_dotted_field_in_body_is_rejected() {
        // Arrange.
        let source = "define f(x) = file.dir\n";
        let parsed = parse_definition_file(source).unwrap();

        // Act.
        let err = DefineEnv::compile(&parsed.defines).unwrap_err();

        // Assert.
        assert_eq!(err.error.message, "unknown name 'file.dir' in definition 'f'");
        assert_eq!(err.error.span.slice(source), "file.dir");
    }

    #[test]
    fn compile_cross_fact_op_in_body_is_rejected() {
        // Arrange.
        let source = "define f() = exists matching A.B on (x)\n";
        let parsed = parse_definition_file(source).unwrap();

        // Act.
        let err = DefineEnv::compile(&parsed.defines).unwrap_err();

        // Assert.
        assert!(err.error.message.contains("cannot be used in a 'define' body"));
    }

    #[test]
    fn compile_unknown_definition_in_body_reports_call_span() {
        // Arrange.
        let source = "define f(x) = nope(x)\n";
        let parsed = parse_definition_file(source).unwrap();

        // Act.
        let err = DefineEnv::compile(&parsed.defines).unwrap_err();

        // Assert.
        assert_eq!(err.error.message, "unknown definition 'nope'");
        assert_eq!(err.error.span.slice(source), "nope");
    }

    #[test]
    fn compile_wrong_arity_in_body_reports_call_span() {
        // Arrange.
        let source = "define g(a, b) = a + b\ndefine f(x) = g(x)\n";
        let parsed = parse_definition_file(source).unwrap();

        // Act.
        let err = DefineEnv::compile(&parsed.defines).unwrap_err();

        // Assert.
        assert_eq!(err.origin, ErrorOrigin::Define(1));
        assert_eq!(err.error.message, "definition 'g' expects 2 argument(s), got 1");
        assert_eq!(err.error.span.slice(source), "g");
    }

    #[test]
    fn compile_direct_recursion_reports_cycle_and_call_span() {
        // Arrange.
        let source = "define a(x) = a(x)\n";
        let parsed = parse_definition_file(source).unwrap();

        // Act.
        let err = DefineEnv::compile(&parsed.defines).unwrap_err();

        // Assert.
        assert_eq!(err.error.message, "recursive definition cycle: a -> a");
        assert_eq!(err.error.span, Span::new(14, 15));
    }

    #[test]
    fn compile_indirect_recursion_reports_cycle_and_closing_call_span() {
        // Arrange.
        let source = "define a(x) = b(x)\ndefine b(x) = a(x)\n";
        let parsed = parse_definition_file(source).unwrap();

        // Act.
        let err = DefineEnv::compile(&parsed.defines).unwrap_err();

        // Assert.
        assert_eq!(err.origin, ErrorOrigin::Define(1));
        assert_eq!(err.error.message, "recursive definition cycle: a -> b -> a");
        assert_eq!(err.error.span.slice(source), "a");
    }

    #[test]
    fn expand_expr_unknown_call_and_wrong_arity_report_call_span() {
        // Arrange.
        let source = r#"
define one(x) = x
source s from "*.s" {
  fact F per file {
    a = missing()
    b = one(file.name, "extra")
  }
}
"#;
        let parsed = parse_definition_file(source).unwrap();
        let env = DefineEnv::compile(&parsed.defines).unwrap();
        let computed = &parsed.source.unwrap().fact_decls[0].computed;

        // Act.
        let err_unknown = env.expand_expr(&computed[0].expr).unwrap_err();
        let err_arity = env.expand_expr(&computed[1].expr).unwrap_err();

        // Assert.
        assert_eq!(err_unknown.message, "unknown definition 'missing'");
        assert_eq!(err_unknown.span.slice(source), "missing");
        assert_eq!(err_arity.message, "definition 'one' expects 1 argument(s), got 2");
        assert_eq!(err_arity.span.slice(source), "one");
    }

    #[test]
    fn expand_expr_preserves_argument_span_from_call_site() {
        // Arrange.
        let source = r#"
define clean(text) = text.lower()
source s from "*.s" {
  fact F per file {
    out = clean(bad_field)
  }
}
"#;
        let parsed = parse_definition_file(source).unwrap();
        let env = DefineEnv::compile(&parsed.defines).unwrap();
        let call = &parsed.source.unwrap().fact_decls[0].computed[0].expr;

        // Act.
        let expanded = env.expand_expr(call).unwrap();

        // Assert.
        assert!(matches!(
            expanded,
            ExprAst::Call { receiver, .. }
                if matches!(receiver.as_ref(), ExprAst::Capture { name, span }
                    if name == "bad_field" && span.slice(source) == "bad_field")
        ));
    }
}
