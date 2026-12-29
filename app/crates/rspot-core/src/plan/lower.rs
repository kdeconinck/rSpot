// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Lowers a parsed [`SourceAst`] into an interned [`SourcePlan`].
use std::collections::{BTreeSet, HashMap};

use super::lower_derive::{find_fact_fields, reject_scoped_pattern_ops};
use super::{
    CommentSpec, ComputedField, CrossFactQuery, DefineEnv, DerivedKeyPair, DerivedRule, FactDef, FactRule, ForbidRule,
    InnerMatch, InterpSpec, JoinExemption, JoinRule, LowerError, MessageTemplate, ResolveQuery, RuleStep, SourcePlan,
    StringEscape, StringSpec, TokenDef, TokenExpr, TokenPattern, UniqueRule, WhereExpr,
};
use crate::{
    BuiltinToken, CommentSpecAst, ComputedFieldAst, CrossFactQueryAst, ExprAst, FactDeclAst, FactRefAst, FactRuleAst,
    Interner, InterpSpecAst, JoinExemptionAst, JoinKind, JoinRelation, JoinRuleAst, LiteralAst, PatternDeclAst,
    PatternItemAst, RuleAst, SourceAst, Span, StringSpecAst, TokenDeclAst, TokenExprAst, TokenId, UniqueRuleAst,
};

pub(super) struct LowerCtx<'a> {
    pub(super) custom_tokens: &'a HashMap<String, TokenExpr>,
    pub(super) pattern_indices: &'a HashMap<String, usize>,
    pub(super) pattern_decls: &'a [PatternDeclAst],
}

/// Lowers `ast` into a [`SourcePlan`], interning identifiers into `interner`.
pub fn lower_source(ast: &SourceAst, interner: &mut Interner) -> Result<SourcePlan, LowerError> {
    lower_source_with_defines(ast, &DefineEnv::empty(), interner)
}

/// Lowers `ast` into a [`SourcePlan`], expanding `define` calls with `defines`.
pub fn lower_source_with_defines(
    ast: &SourceAst,
    defines: &DefineEnv,
    interner: &mut Interner,
) -> Result<SourcePlan, LowerError> {
    if let Some(set_ref) = &ast.file_set
        && ast.includes.is_empty()
    {
        return Err(LowerError::new(
            format!("unknown file set '{}'", set_ref.value),
            set_ref.span,
        ));
    }
    let name = interner.intern(&ast.name);
    let comments = lower_comments(&ast.comments)?;
    let strings = lower_strings(&ast.strings)?;
    let interpolations = lower_interpolations(&ast.interpolations)?;
    let custom_tokens = lower_token_decls(&ast.token_decls)?;
    let pattern_indices = collect_pattern_indices(&ast.pattern_decls, &custom_tokens)?;
    let ctx = LowerCtx {
        custom_tokens: &custom_tokens,
        pattern_indices: &pattern_indices,
        pattern_decls: &ast.pattern_decls,
    };
    let mut tokens: Vec<TokenDef> = Vec::new();
    let mut patterns = Vec::with_capacity(ast.pattern_decls.len());

    for decl in &ast.pattern_decls {
        patterns.push(lower_pattern_item(&decl.body, &ctx, &mut tokens, None)?);
    }

    let mut facts = Vec::with_capacity(ast.fact_decls.len());
    let mut fact_names = BTreeSet::new();

    for decl in &ast.fact_decls {
        if !fact_names.insert(decl.name.clone()) {
            return Err(LowerError::new(
                format!("duplicate fact '{}'", decl.name),
                decl.name_span,
            ));
        }

        facts.push(lower_fact_decl(decl, &ctx, defines, &mut tokens)?);
    }

    let mut rules: Vec<ForbidRule> = Vec::with_capacity(ast.rules.len());

    for rule in &ast.rules {
        rules.push(lower_forbid_rule(rule, &ctx, defines, &mut tokens, interner)?);
    }

    let mut fact_rules = Vec::with_capacity(ast.fact_rules.len());

    for rule in &ast.fact_rules {
        fact_rules.push(lower_fact_rule(rule, &facts, &ctx, defines, interner)?);
    }

    let mut unique_rules = Vec::with_capacity(ast.unique_rules.len());

    for rule in &ast.unique_rules {
        unique_rules.push(lower_unique_rule(rule, &facts, interner)?);
    }

    validate_custom_token_overlaps(&tokens, &ast.token_decls)?;

    Ok(SourcePlan {
        name,
        file_set: ast.file_set.as_ref().map(|lit| lit.value.clone()),
        includes: ast.includes.clone(),
        excludes: ast.excludes.clone(),
        presets: ast.presets.clone(),
        comments,
        strings,
        interpolations,
        tokens,
        patterns,
        facts,
        rules,
        fact_rules,
        unique_rules,
    })
}

fn lower_forbid_rule(
    rule: &RuleAst,
    ctx: &LowerCtx<'_>,
    defines: &DefineEnv,
    tokens: &mut Vec<TokenDef>,
    interner: &mut Interner,
) -> Result<ForbidRule, LowerError> {
    let mut captures = validate_guaranteed_captures(&rule.pattern, rule.id_span)?;
    let steps = lower_rule_steps(&rule.pattern, ctx, tokens, None)?;
    let inner_match = match &rule.inner_match {
        Some(inner_items) => {
            captures.extend(validate_guaranteed_captures(inner_items, rule.id_span)?);
            let sub = lower_subpattern(inner_items, ctx)?;
            Some(InnerMatch {
                steps: sub.steps,
                tokens: sub.tokens,
                patterns: sub.patterns,
            })
        }
        None => None,
    };
    let filter = lower_forbid_filter(rule.filter.as_ref(), &captures, ctx, defines)?;
    let report = lower_report(rule, &captures)?;
    let message = MessageTemplate::compile(&rule.message.value, &captures, rule.message.span)?;
    let why = compile_optional_why(rule.why.as_ref(), &captures)?;

    Ok(ForbidRule {
        id: interner.intern(&rule.id),
        severity: rule.severity,
        steps,
        inner_match,
        captures: captures.into_iter().collect(),
        filter,
        excludes: rule.excludes.clone(),
        report,
        message,
        why,
        tags: rule.tags.clone(),
    })
}

fn lower_forbid_filter(
    filter: Option<&ExprAst>,
    captures: &BTreeSet<String>,
    ctx: &LowerCtx<'_>,
    defines: &DefineEnv,
) -> Result<Option<WhereExpr>, LowerError> {
    let Some(expr) = filter else {
        return Ok(None);
    };
    let expr = defines.expand_expr(expr)?;
    reject_cross_fact_ops(&expr, "a 'forbid' rule")?;
    Ok(Some(lower_expr(&expr, captures, ctx)?))
}

fn compile_optional_why(
    why: Option<&LiteralAst>,
    allowed: &BTreeSet<String>,
) -> Result<Option<MessageTemplate>, LowerError> {
    why.map(|lit| MessageTemplate::compile(&lit.value, allowed, lit.span))
        .transpose()
}

/// Lowers top-level cross-file and cross-source join rules against all compiled source plans.
pub fn lower_join_rules(
    join_asts: &[JoinRuleAst],
    plans: &[SourcePlan],
    interner: &mut Interner,
) -> Result<Vec<JoinRule>, LowerError> {
    lower_join_rules_with_derived(join_asts, plans, &[], interner)
}

/// Lowers top-level join rules against both extracted source facts and derived facts.
pub fn lower_join_rules_with_derived(
    join_asts: &[JoinRuleAst],
    plans: &[SourcePlan],
    derived: &[DerivedRule],
    interner: &mut Interner,
) -> Result<Vec<JoinRule>, LowerError> {
    lower_join_rules_with_defines(join_asts, plans, derived, &DefineEnv::empty(), interner)
}

/// Lowers top-level join rules, expanding `define` calls inside `unless` conditions.
pub fn lower_join_rules_with_defines(
    join_asts: &[JoinRuleAst],
    plans: &[SourcePlan],
    derived: &[DerivedRule],
    defines: &DefineEnv,
    interner: &mut Interner,
) -> Result<Vec<JoinRule>, LowerError> {
    let mut lowered = Vec::with_capacity(join_asts.len());
    let env = JoinLowerEnv {
        plans,
        derived,
        defines,
    };

    for rule in join_asts {
        lowered.push(lower_single_join_rule(rule, &env, interner)?);
    }

    Ok(lowered)
}

struct JoinLowerEnv<'a> {
    plans: &'a [SourcePlan],
    derived: &'a [DerivedRule],
    defines: &'a DefineEnv,
}

fn lower_single_join_rule(
    rule: &JoinRuleAst,
    env: &JoinLowerEnv<'_>,
    interner: &mut Interner,
) -> Result<JoinRule, LowerError> {
    let left_fields = find_fact_fields(env.plans, env.derived, interner, &rule.left)?;
    let right_fields = find_fact_fields(env.plans, env.derived, interner, &rule.right)?;
    let has_parent = rule.kind == JoinKind::Forbid && rule.relation == JoinRelation::Within;
    let allowed = build_join_allowed_fields(&left_fields, has_parent.then_some(&right_fields));
    let on = validate_join_keys(rule, &left_fields, &right_fields)?;
    let exemptions = lower_join_exemptions(
        rule,
        env.plans,
        env.derived,
        env.defines,
        interner,
        has_parent.then_some(&right_fields),
    )?;
    let message = MessageTemplate::compile(&rule.message.value, &allowed, rule.message.span)?;
    let why = compile_optional_why(rule.why.as_ref(), &allowed)?;

    Ok(JoinRule {
        id: interner.intern(&rule.id),
        severity: rule.severity,
        kind: rule.kind,
        left_source: rule.left.source_name.clone(),
        left_fact: rule.left.fact_name.clone(),
        right_source: rule.right.source_name.clone(),
        right_fact: rule.right.fact_name.clone(),
        on,
        relation: rule.relation,
        exemptions,
        message,
        why,
        tags: rule.tags.clone(),
    })
}

fn build_join_allowed_fields(
    left_fields: &BTreeSet<String>,
    parent_fields: Option<&BTreeSet<String>>,
) -> BTreeSet<String> {
    let mut allowed: BTreeSet<String> = CROSS_META_KEYS.into_iter().map(str::to_string).collect();
    allowed.extend(left_fields.iter().cloned());
    if let Some(right_fields) = parent_fields {
        allowed.extend(right_fields.iter().map(|field| format!("parent.{field}")));
    }

    allowed
}

fn validate_join_keys(
    rule: &JoinRuleAst,
    left_fields: &BTreeSet<String>,
    right_fields: &BTreeSet<String>,
) -> Result<Vec<String>, LowerError> {
    let mut on = Vec::with_capacity(rule.on.len());
    for key in &rule.on {
        check_join_key(key, &rule.left, left_fields)?;
        check_join_key(key, &rule.right, right_fields)?;
        on.push(key.value.clone());
    }

    Ok(on)
}

pub(super) fn check_join_key(key: &LiteralAst, fact: &FactRefAst, fields: &BTreeSet<String>) -> Result<(), LowerError> {
    if fields.contains(&key.value) {
        return Ok(());
    }

    Err(LowerError::new(
        format!(
            "unknown join key '{}' on '{}.{}'",
            key.value, fact.source_name, fact.fact_name
        ),
        key.span,
    ))
}

/// Lowers the `unless` clauses of `rule`; conditions may use left fields (plus `parent.*` for `forbid ... within`).
fn lower_join_exemptions(
    rule: &JoinRuleAst,
    plans: &[SourcePlan],
    derived: &[DerivedRule],
    defines: &DefineEnv,
    interner: &mut Interner,
    parent_fields: Option<&BTreeSet<String>>,
) -> Result<Vec<JoinExemption>, LowerError> {
    let left_fields = find_fact_fields(plans, derived, interner, &rule.left)?;
    let mut condition_fields = left_fields.clone();
    let mut span_meta = BTreeSet::from(["span".to_string()]);

    if let Some(fields) = parent_fields {
        condition_fields.extend(fields.iter().map(|field| format!("parent.{field}")));
        span_meta.insert("parent.span".to_string());
    }

    let (tokens, patterns) = (HashMap::new(), HashMap::new());
    let ctx = LowerCtx {
        custom_tokens: &tokens,
        pattern_indices: &patterns,
        pattern_decls: &[],
    };

    rule.exemptions
        .iter()
        .map(|exemption| match exemption {
            JoinExemptionAst::Condition(expr) => {
                let expr = defines.expand_expr(expr)?;
                reject_cross_fact_ops(&expr, "a join 'unless' condition")?;
                reject_span_ordering(&expr, &span_meta)?;
                Ok(JoinExemption::Condition(lower_expr(&expr, &condition_fields, &ctx)?))
            }
            JoinExemptionAst::Related { relation, fact, on } => {
                let fields = find_fact_fields(plans, derived, interner, fact)?;

                for key in on {
                    check_join_key(key, &rule.left, &left_fields)?;
                    check_join_key(key, fact, &fields)?;
                }

                Ok(JoinExemption::Related {
                    relation: *relation,
                    source: fact.source_name.clone(),
                    fact: fact.fact_name.clone(),
                    on: on.iter().map(|key| key.value.clone()).collect(),
                })
            }
        })
        .collect()
}

/// Validates `report <capture>`: it must name a guaranteed capture and cannot be combined with a nested `match`.
fn lower_report(rule: &crate::RuleAst, captures: &BTreeSet<String>) -> Result<Option<String>, LowerError> {
    let Some(report) = &rule.report else {
        return Ok(None);
    };

    if rule.inner_match.is_some() {
        return Err(LowerError::new(
            "'report' cannot be combined with a nested 'match'",
            report.span,
        ));
    }

    if !captures.contains(&report.value) {
        return Err(LowerError::new(
            format!("unknown capture '{}' in 'report'", report.value),
            report.span,
        ));
    }

    Ok(Some(report.value.clone()))
}

pub(super) fn fact_field_set(def: &FactDef) -> BTreeSet<String> {
    let mut fields: BTreeSet<String> = [
        "file.path",
        "file.dir",
        "file.name",
        "file.ext",
        "line",
        "end_line",
        "start",
        "end",
        "span",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();
    fields.extend(def.fields.iter().cloned());
    fields.extend(def.computed.iter().map(|field| field.name.clone()));
    fields.extend(def.deferred_computed.iter().map(|field| field.name.clone()));

    fields
}

fn lower_unique_rule(
    rule: &UniqueRuleAst,
    facts: &[FactDef],
    interner: &mut Interner,
) -> Result<UniqueRule, LowerError> {
    let Some(def) = facts.iter().find(|def| def.name == rule.fact_name) else {
        return Err(LowerError::new(
            format!("unknown fact '{}'", rule.fact_name),
            rule.fact_span,
        ));
    };

    let known_fields = collect_fact_rule_fields(def);
    let mut keys = Vec::with_capacity(rule.keys.len());

    for key in &rule.keys {
        if !known_fields.contains(&key.value) {
            return Err(LowerError::new(
                format!("unknown field '{}' on fact '{}'", key.value, def.name),
                key.span,
            ));
        }

        keys.push(key.value.clone());
    }

    let allowed: BTreeSet<String> = keys.iter().cloned().collect();
    let message = MessageTemplate::compile(&rule.message.value, &allowed, rule.message.span)?;
    let why = compile_optional_why(rule.why.as_ref(), &allowed)?;

    Ok(UniqueRule {
        id: interner.intern(&rule.id),
        severity: rule.severity,
        fact_name: rule.fact_name.clone(),
        keys,
        excludes: rule.excludes.clone(),
        message,
        why,
        tags: rule.tags.clone(),
    })
}

fn collect_fact_rule_fields(def: &FactDef) -> BTreeSet<String> {
    let mut fields: BTreeSet<String> = [
        "file.path",
        "file.dir",
        "file.name",
        "file.ext",
        "line",
        "start",
        "end",
        "span",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();
    fields.extend(def.fields.iter().cloned());
    fields.extend(def.computed.iter().map(|field| field.name.clone()));
    fields.extend(def.deferred_computed.iter().map(|field| field.name.clone()));

    fields
}

fn lower_fact_rule(
    rule: &FactRuleAst,
    facts: &[FactDef],
    ctx: &LowerCtx<'_>,
    defines: &DefineEnv,
    interner: &mut Interner,
) -> Result<FactRule, LowerError> {
    let Some(def) = facts.iter().find(|def| def.name == rule.fact_name) else {
        return Err(LowerError::new(
            format!("unknown fact '{}'", rule.fact_name),
            rule.fact_span,
        ));
    };

    let mut allowed: BTreeSet<String> = collect_fact_rule_fields(def)
        .into_iter()
        .map(|name| format!("{}.{name}", rule.var))
        .collect();
    let (filter, filter_has_cross) = lower_fact_rule_filter(rule, def, &mut allowed, ctx, defines)?;
    let message = MessageTemplate::compile(&rule.message.value, &allowed, rule.message.span)?;
    let why = compile_optional_why(rule.why.as_ref(), &allowed)?;

    Ok(FactRule {
        id: interner.intern(&rule.id),
        severity: rule.severity,
        var: rule.var.clone(),
        fact_name: rule.fact_name.clone(),
        filter,
        excludes: rule.excludes.clone(),
        message,
        why,
        deferred: def.has_cross_computed() || filter_has_cross,
        tags: rule.tags.clone(),
    })
}

fn lower_fact_rule_filter(
    rule: &FactRuleAst,
    def: &FactDef,
    allowed: &mut BTreeSet<String>,
    ctx: &LowerCtx<'_>,
    defines: &DefineEnv,
) -> Result<(Option<WhereExpr>, bool), LowerError> {
    let Some(raw_filter) = &rule.filter else {
        return Ok((None, false));
    };

    let expanded = defines.expand_expr(raw_filter)?;
    let has_cross = expr_has_cross_fact(&expanded);
    if has_cross {
        allowed.insert(format!("{}.end_line", rule.var));
        reject_scoped_pattern_ops(&expanded)?;
    }

    if !fact_defines_span(def) {
        let span_meta = BTreeSet::from([format!("{}.span", rule.var)]);
        reject_span_ordering(&expanded, &span_meta)?;
    }

    Ok((Some(lower_expr(&expanded, allowed, ctx)?), has_cross))
}

fn fact_defines_span(def: &FactDef) -> bool {
    def.fields.iter().any(|name| name == "span")
        || def.computed.iter().any(|field| field.name == "span")
        || def.deferred_computed.iter().any(|field| field.name == "span")
}

/// Implicit file metadata usable inside computed fact fields.
pub(crate) const FILE_METADATA_KEYS: [&str; 4] = ["file.path", "file.dir", "file.name", "file.ext"];

/// All implicit metadata keys exposed after extraction during cross-fact evaluation.
const CROSS_META_KEYS: [&str; 9] = [
    "file.path",
    "file.dir",
    "file.name",
    "file.ext",
    "line",
    "end_line",
    "start",
    "end",
    "span",
];

fn lower_fact_decl(
    decl: &FactDeclAst,
    ctx: &LowerCtx<'_>,
    defines: &DefineEnv,
    tokens: &mut Vec<TokenDef>,
) -> Result<FactDef, LowerError> {
    let shape = lower_fact_shape(decl, ctx, tokens)?;
    let mut known_fields = shape.known_fields;
    let fields = known_fields.iter().cloned().collect();
    let mut computed = Vec::with_capacity(decl.computed.len());
    let mut deferred_computed = Vec::new();
    let mut deferred_names = BTreeSet::new();

    for field in &decl.computed {
        let (lowered_field, is_deferred) =
            lower_computed_field(&decl.name, field, &known_fields, &deferred_names, ctx, defines)?;
        known_fields.insert(lowered_field.name.clone());
        if is_deferred {
            deferred_names.insert(lowered_field.name.clone());
            deferred_computed.push(lowered_field);
        } else {
            computed.push(lowered_field);
        }
    }

    Ok(FactDef {
        name: decl.name.clone(),
        per_file: decl.per_file,
        steps: shape.steps,
        inner_match: shape.inner_match,
        fields,
        computed,
        deferred_computed,
    })
}

struct FactShape {
    known_fields: BTreeSet<String>,
    steps: Vec<RuleStep>,
    inner_match: Option<InnerMatch>,
}

fn lower_fact_shape(
    decl: &FactDeclAst,
    ctx: &LowerCtx<'_>,
    tokens: &mut Vec<TokenDef>,
) -> Result<FactShape, LowerError> {
    if decl.per_file {
        return Ok(FactShape {
            known_fields: BTreeSet::new(),
            steps: Vec::new(),
            inner_match: None,
        });
    }

    let mut known_fields = validate_guaranteed_captures(&decl.pattern, decl.name_span)?;
    let steps = lower_rule_steps(&decl.pattern, ctx, tokens, None)?;
    let inner_match = match &decl.inner_match {
        Some(items) => {
            known_fields.extend(validate_guaranteed_captures(items, decl.name_span)?);
            let sub = lower_subpattern(items, ctx)?;
            Some(InnerMatch {
                steps: sub.steps,
                tokens: sub.tokens,
                patterns: sub.patterns,
            })
        }
        None => None,
    };

    Ok(FactShape {
        known_fields,
        steps,
        inner_match,
    })
}

fn lower_computed_field(
    fact_name: &str,
    field: &ComputedFieldAst,
    known_fields: &BTreeSet<String>,
    deferred_names: &BTreeSet<String>,
    ctx: &LowerCtx<'_>,
    defines: &DefineEnv,
) -> Result<(ComputedField, bool), LowerError> {
    if known_fields.contains(&field.name) {
        return Err(LowerError::new(
            format!("duplicate field '{}' on fact '{fact_name}'", field.name),
            field.name_span,
        ));
    }

    let expanded = defines.expand_expr(&field.expr)?;
    let is_deferred = expr_has_cross_fact(&expanded) || expr_reads_any(&expanded, deferred_names);
    let mut scope = known_fields.clone();

    if is_deferred {
        reject_scoped_pattern_ops(&expanded)?;
        let span_meta = BTreeSet::from(["span".to_string()]);
        reject_span_ordering(&expanded, &span_meta)?;
        scope.extend(CROSS_META_KEYS.iter().map(|key| (*key).to_string()));
    } else {
        scope.extend(FILE_METADATA_KEYS.iter().map(|key| (*key).to_string()));
    }

    let expr = lower_expr(&expanded, &scope, ctx)?;
    Ok((
        ComputedField {
            name: field.name.clone(),
            expr,
        },
        is_deferred,
    ))
}

fn collect_pattern_indices(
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
pub(super) fn reject_span_ordering(expr: &ExprAst, span_meta: &BTreeSet<String>) -> Result<(), LowerError> {
    if span_meta.is_empty() {
        return Ok(());
    }

    match expr {
        ExprAst::Compare { op, left, right } => {
            check_compare_span_ordering(*op, left, right, span_meta)?;
            reject_span_ordering(left, span_meta)?;
            reject_span_ordering(right, span_meta)
        }
        ExprAst::Not(inner) => reject_span_ordering(inner, span_meta),
        ExprAst::In { value, items, .. } => {
            reject_span_ordering(value, span_meta)?;
            for item in items {
                reject_span_ordering(item, span_meta)?;
            }
            Ok(())
        }
        ExprAst::And(left, right)
        | ExprAst::Or(left, right)
        | ExprAst::Concat(left, right)
        | ExprAst::Sub(left, right) => {
            reject_span_ordering(left, span_meta)?;
            reject_span_ordering(right, span_meta)
        }
        ExprAst::Call { receiver, args, .. } => {
            reject_span_ordering(receiver, span_meta)?;
            for arg in args {
                reject_span_ordering(arg, span_meta)?;
            }
            Ok(())
        }
        ExprAst::Quantify { var, predicate, .. } => {
            if span_meta.contains(var) {
                let mut inner_meta = span_meta.clone();
                inner_meta.remove(var);
                reject_span_ordering(predicate, &inner_meta)
            } else {
                reject_span_ordering(predicate, span_meta)
            }
        }
        ExprAst::Item { index, .. } => reject_span_ordering(index, span_meta),
        ExprAst::Resolve { text, .. } => reject_span_ordering(text, span_meta),
        ExprAst::CallDefine { args, .. } => {
            for arg in args {
                reject_span_ordering(arg, span_meta)?;
            }
            Ok(())
        }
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
        | ExprAst::Format { .. }
        | ExprAst::SumFact { .. }
        | ExprAst::LookupFact { .. } => Ok(()),
    }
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

pub(super) fn lower_expr(
    ast: &ExprAst,
    allowed: &BTreeSet<String>,
    ctx: &LowerCtx<'_>,
) -> Result<WhereExpr, LowerError> {
    match ast {
        ExprAst::String(text) => Ok(WhereExpr::String(text.clone())),
        ExprAst::Int(num) => Ok(WhereExpr::Int(*num)),
        ExprAst::Bool(flag) => Ok(WhereExpr::Bool(*flag)),
        ExprAst::Capture { name, span } => {
            if !allowed.contains(name) {
                return Err(LowerError::new(
                    format!("unknown capture '{name}' in where clause"),
                    *span,
                ));
            }

            Ok(WhereExpr::Capture(name.clone()))
        }
        ExprAst::Not(inner) => Ok(WhereExpr::Not(Box::new(lower_expr(inner, allowed, ctx)?))),
        ExprAst::Compare { op, left, right } => Ok(WhereExpr::Compare {
            op: *op,
            left: Box::new(lower_expr(left, allowed, ctx)?),
            right: Box::new(lower_expr(right, allowed, ctx)?),
        }),
        ExprAst::In { value, items, negated } => Ok(WhereExpr::In {
            value: Box::new(lower_expr(value, allowed, ctx)?),
            items: items
                .iter()
                .map(|item| lower_expr(item, allowed, ctx))
                .collect::<Result<Vec<_>, _>>()?,
            negated: *negated,
        }),
        ExprAst::And(left, right) => Ok(WhereExpr::And(
            Box::new(lower_expr(left, allowed, ctx)?),
            Box::new(lower_expr(right, allowed, ctx)?),
        )),
        ExprAst::Or(left, right) => Ok(WhereExpr::Or(
            Box::new(lower_expr(left, allowed, ctx)?),
            Box::new(lower_expr(right, allowed, ctx)?),
        )),
        ExprAst::Call {
            receiver, method, args, ..
        } => {
            let lowered_args = args
                .iter()
                .map(|expr| lower_expr(expr, allowed, ctx))
                .collect::<Result<Vec<_>, _>>()?;

            Ok(WhereExpr::Call {
                receiver: Box::new(lower_expr(receiver, allowed, ctx)?),
                method: *method,
                args: lowered_args,
            })
        }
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
        ExprAst::GroupSum { span, .. } => Err(LowerError::new(
            "group 'sum(field)' can only be used in a 'group' rule",
            *span,
        )),
        ExprAst::GroupCount { span, .. } => Err(LowerError::new(
            "group 'count(...)' can only be used in a 'group' rule",
            *span,
        )),
        ExprAst::Quantify {
            kind,
            var,
            target,
            target_span,
            separator,
            separator_span,
            predicate,
        } => {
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
        ExprAst::Concat(left, right) => Ok(WhereExpr::Concat(
            Box::new(lower_expr(left, allowed, ctx)?),
            Box::new(lower_expr(right, allowed, ctx)?),
        )),
        ExprAst::Sub(left, right) => Ok(WhereExpr::Sub(
            Box::new(lower_expr(left, allowed, ctx)?),
            Box::new(lower_expr(right, allowed, ctx)?),
        )),
        ExprAst::Format { template } => Ok(WhereExpr::Format(MessageTemplate::compile(
            &template.value,
            allowed,
            template.span,
        )?)),
        ExprAst::Resolve {
            text,
            target,
            key,
            value,
            open,
            close,
        } => {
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
    }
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

fn expr_has_cross_fact(expr: &ExprAst) -> bool {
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
        ExprAst::Quantify { predicate, .. } => expr_has_cross_fact(predicate),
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
        | ExprAst::Format { .. } => false,
    }
}

fn expr_reads_any(expr: &ExprAst, names: &BTreeSet<String>) -> bool {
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
        ExprAst::Quantify { predicate, .. } => expr_reads_any(predicate, names),
        ExprAst::Item { index, .. } => expr_reads_any(index, names),
        ExprAst::Format { template } => super::template::extract_placeholder_names(&template.value)
            .iter()
            .any(|name| names.contains(name)),
        ExprAst::Resolve { text, .. } => expr_reads_any(text, names),
        ExprAst::String(_)
        | ExprAst::Int(_)
        | ExprAst::Bool(_)
        | ExprAst::Contains { .. }
        | ExprAst::Count { .. }
        | ExprAst::GroupCount { .. }
        | ExprAst::GroupSum { .. }
        | ExprAst::ItemCount { .. }
        | ExprAst::ExistsFact { .. }
        | ExprAst::CountFact { .. }
        | ExprAst::SumFact { .. }
        | ExprAst::LookupFact { .. } => false,
    }
}

pub(super) fn reject_cross_fact_ops(expr: &ExprAst, context: &str) -> Result<(), LowerError> {
    match expr {
        ExprAst::ExistsFact { query }
        | ExprAst::CountFact { query }
        | ExprAst::SumFact { query, .. }
        | ExprAst::LookupFact { query, .. } => Err(LowerError::new(
            format!("cross-fact expressions cannot be used in {context}"),
            query.target.span,
        )),
        ExprAst::Resolve { target, .. } => Err(LowerError::new(
            format!("cross-fact expressions cannot be used in {context}"),
            target.span,
        )),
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
            for item in items {
                reject_cross_fact_ops(item, context)?;
            }
            Ok(())
        }
        ExprAst::Call { receiver, args, .. } => {
            reject_cross_fact_ops(receiver, context)?;
            for arg in args {
                reject_cross_fact_ops(arg, context)?;
            }
            Ok(())
        }
        ExprAst::CallDefine { args, .. } => {
            for arg in args {
                reject_cross_fact_ops(arg, context)?;
            }
            Ok(())
        }
        ExprAst::Quantify { predicate, .. } => reject_cross_fact_ops(predicate, context),
        ExprAst::Item { index, .. } => reject_cross_fact_ops(index, context),
        ExprAst::String(_)
        | ExprAst::Int(_)
        | ExprAst::Bool(_)
        | ExprAst::Capture { .. }
        | ExprAst::Contains { .. }
        | ExprAst::Count { .. }
        | ExprAst::GroupCount { .. }
        | ExprAst::GroupSum { .. }
        | ExprAst::ItemCount { .. }
        | ExprAst::Format { .. } => Ok(()),
    }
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

/// Remaps global pattern indices to a sub-pattern's own local pattern table.
struct LocalPatterns {
    bodies: Vec<RuleStep>,
    indices: HashMap<usize, usize>,
}

/// Self-contained sub-pattern whose steps and pattern bodies reference only its own tables.
struct LoweredSubPattern {
    steps: Vec<RuleStep>,
    tokens: Vec<TokenDef>,
    patterns: Vec<RuleStep>,
}

/// Lowers a sub-pattern into self-contained `steps`, `tokens`, and `patterns`.
fn lower_subpattern(items: &[PatternItemAst], ctx: &LowerCtx<'_>) -> Result<LoweredSubPattern, LowerError> {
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
fn lower_named_pattern(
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

fn validate_guaranteed_captures(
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

fn lower_rule_steps(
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

/// Rejects custom `token` definitions that can swallow other tokens or compete unpredictably in the shared lexer.
fn validate_custom_token_overlaps(tokens: &[TokenDef], decls: &[TokenDeclAst]) -> Result<(), LowerError> {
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

fn lower_pattern_item(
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

fn lower_interpolations(specs: &[InterpSpecAst]) -> Result<Vec<InterpSpec>, LowerError> {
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

fn lower_strings(specs: &[StringSpecAst]) -> Result<Vec<StringSpec>, LowerError> {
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

fn lower_token_decls(decls: &[TokenDeclAst]) -> Result<HashMap<String, TokenExpr>, LowerError> {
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

fn lower_token_expr(ast: &TokenExprAst) -> Result<TokenExpr, LowerError> {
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

fn intern_token(tokens: &mut Vec<TokenDef>, pattern: TokenPattern) -> TokenId {
    if let Some(existing) = tokens.iter().find(|def| def.pattern == pattern) {
        return existing.id;
    }

    let id = TokenId(u32::try_from(tokens.len()).expect("token table exceeds u32::MAX"));
    tokens.push(TokenDef { id, pattern });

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
                rule.steps.as_slice(),
                rule.message.parts()
            ),
            (
                "NO_TODO",
                Severity::Warn,
                [crate::RuleStep::Token(TokenId(0))].as_slice(),
                [crate::TemplatePart::Literal("Remove TODO.".to_string())].as_slice()
            )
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
    fn lower_source_sets_verbatim_string_escape_to_doubled_end() {
        // Arrange.
        let source = r#"source cs from "**/*.cs" { ignore strings "@\"".."\"" }"#;
        let ast = parse_definition(source).unwrap();
        let mut interner = Interner::new();

        // Act.
        let plan = lower_source(&ast, &mut interner).unwrap();

        // Assert.
        assert_eq!(plan.strings[0].escape, crate::StringEscape::DoubledEnd);
    }

    #[test]
    fn lower_source_sets_backtick_string_escape_to_none() {
        // Arrange.
        let source = r#"source go from "**/*.go" { ignore strings "`" }"#;
        let ast = parse_definition(source).unwrap();
        let mut interner = Interner::new();

        // Act.
        let plan = lower_source(&ast, &mut interner).unwrap();

        // Assert.
        assert_eq!(plan.strings[0].escape, crate::StringEscape::None);
    }

    #[test]
    fn lower_source_empty_string_delimiter_returns_error() {
        // Arrange.
        let source = r#"source cs from "**/*.cs" { ignore strings "" }"#;
        let ast = parse_definition(source).unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(err.message, "string delimiter must not be empty");
    }

    #[test]
    fn lower_source_derives_interpolation_closing_delimiters() {
        // Arrange.
        let source = r#"source js from "**/*.js" { ignore strings "`" except "`".."${" }"#;
        let ast = parse_definition(source).unwrap();
        let mut interner = Interner::new();

        // Act.
        let plan = lower_source(&ast, &mut interner).unwrap();

        // Assert.
        let interp = &plan.interpolations[0];

        assert_eq!((interp.end.as_str(), interp.expr_close), ("`", '}'));
    }

    #[test]
    fn lower_source_unsupported_interpolation_delimiter_returns_error() {
        // Arrange.
        let source = r#"source cs from "**/*.cs" { ignore strings "\"" except "$\"".."<" }"#;
        let ast = parse_definition(source).unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(
            err.message,
            "unsupported interpolation delimiter '<'; expected '{', '(', or '['"
        );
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
    fn lower_source_builtin_token_registers_builtin_pattern() {
        // Arrange.
        let source = r#"source x from "*.x" { warn R forbid ident message "m" }"#;
        let ast = parse_definition(source).unwrap();
        let mut interner = Interner::new();

        // Act.
        let plan = lower_source(&ast, &mut interner).unwrap();

        // Assert.
        assert_eq!(plan.tokens[0].pattern, crate::TokenPattern::Ident);
    }

    #[test]
    fn lower_source_unknown_custom_token_returns_error() {
        // Arrange.
        let source = r#"source x from "*.x" { warn R forbid missing message "m" }"#;
        let ast = parse_definition(source).unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(err.message, "unknown token or pattern 'missing'");
    }

    #[test]
    fn lower_source_reversed_char_range_returns_error() {
        // Arrange.
        let source = r#"source x from "*.x" { token bad = 'z'..'a' }"#;
        let ast = parse_definition(source).unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(err.message, "character range 'z'..'a' is reversed");
    }

    #[test]
    fn lower_source_unknown_where_capture_returns_error() {
        // Arrange.
        let source = r#"source x from "*.x" { warn R forbid a:int where missing > 1 message "m" }"#;
        let ast = parse_definition(source).unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(err.message, "unknown capture 'missing' in where clause");
    }

    #[test]
    fn lower_source_unknown_message_placeholder_returns_error() {
        // Arrange.
        let source = r#"source x from "*.x" { warn R forbid target:ident message "Bad '{missing}'." }"#;
        let ast = parse_definition(source).unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(err.message, "unknown placeholder '{missing}' in message template");
    }

    #[test]
    fn lower_source_unknown_why_placeholder_returns_error() {
        // Arrange.
        let source = r#"source x from "*.x" { warn R forbid target:ident message "ok" why "See '{nope}'." }"#;
        let ast = parse_definition(source).unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(err.message, "unknown placeholder '{nope}' in message template");
    }

    #[test]
    fn lower_source_partial_alternation_capture_returns_error() {
        // Arrange.
        let source = r#"source x from "*.x" { warn R forbid (verb:"get" | "post") message "m" }"#;
        let ast = parse_definition(source).unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(err.message, "capture 'verb' is not bound on every alternation branch");
    }

    #[test]
    fn lower_source_optional_capture_returns_error() {
        // Arrange.
        let source = r#"source x from "*.x" { warn R forbid (name:ident)? "x" message "m" }"#;
        let ast = parse_definition(source).unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(
            err.message,
            "capture 'name' inside an optional group is not guaranteed to match"
        );
    }

    #[test]
    fn lower_source_all_branches_binding_same_capture_succeeds() {
        // Arrange.
        let source = r#"source x from "*.x" { warn R forbid (verb:"get" | verb:"post") message "m" }"#;
        let ast = parse_definition(source).unwrap();
        let mut interner = Interner::new();

        // Act.
        let plan = lower_source(&ast, &mut interner).unwrap();

        // Assert.
        assert_eq!(plan.rules[0].captures, vec!["verb"]);
    }

    #[test]
    fn lower_source_duplicate_pattern_returns_error() {
        // Arrange.
        let source = r#"source x from "*.x" { pattern p = "a" pattern p = "b" }"#;
        let ast = parse_definition(source).unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(err.message, "duplicate pattern 'p'");
    }

    #[test]
    fn lower_source_leading_ellipsis_returns_error() {
        // Arrange.
        let source = r#"source x from "*.x" { warn R forbid ... ")" message "m" }"#;
        let ast = parse_definition(source).unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(err.message, "'...' cannot start a pattern");
    }

    #[test]
    fn lower_source_trailing_ellipsis_returns_error() {
        // Arrange.
        let source = r#"source x from "*.x" { warn R forbid "(" ... message "m" }"#;
        let ast = parse_definition(source).unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(err.message, "'...' must be followed by an anchor token");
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

    #[test]
    fn lower_source_overlapping_custom_tokens_returns_error() {
        // Arrange.
        let ast = parse_definition(
            r#"
source cs from "*.cs" {
  token word = ('a'..'z')+
  token tag  = 'a' ('a'..'z')*
  warn R1 forbid word message "w"
  warn R2 forbid tag  message "t"
}
"#,
        )
        .unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert!(err.message.contains("overlap at starting character 'a'"));
    }

    #[test]
    fn lower_source_custom_token_swallowing_symbol_literal_returns_error() {
        // Arrange.
        let ast = parse_definition(
            r#"
source cs from "*.cs" {
  token pair = ('a'..'z')+ ':' ('a'..'z')+
  warn R1 forbid pair message "p"
  warn R2 forbid "foo" ":" "bar" message "c"
}
"#,
        )
        .unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert!(err.message.contains("can match symbol literal ':'"));
    }

    #[test]
    fn lower_source_report_of_unknown_capture_returns_error() {
        // Arrange.
        let ast =
            parse_definition(r#"source x from "*.x" { warn R forbid "a" v:ident report w message "m" }"#).unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(err.message, "unknown capture 'w' in 'report'");
    }

    #[test]
    fn lower_source_report_with_nested_match_returns_error() {
        // Arrange.
        let ast =
            parse_definition(r#"source x from "*.x" { warn R forbid "a" v:parens match ("b") report v message "m" }"#)
                .unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(err.message, "'report' cannot be combined with a nested 'match'");
    }

    #[test]
    fn lower_source_count_unknown_capture_returns_error() {
        // Arrange.
        let ast =
            parse_definition(r#"source x from "*.x" { warn R forbid a:braces where count(b, "x") > 0 message "m" }"#)
                .unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(err.message, "unknown capture 'b' in where clause");
    }

    #[test]
    fn lower_source_group_count_outside_group_rule_returns_error() {
        // Arrange.
        let ast = parse_definition(r#"source x from "*.x" { warn R forbid a:braces where count() > 0 message "m" }"#)
            .unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(err.message, "group 'count(...)' can only be used in a 'group' rule");
    }

    #[test]
    fn lower_source_count_recursive_pattern_stores_local_pattern_table() {
        // Arrange.
        let ast = parse_definition(
            r#"
source x from "*.x" {
  pattern unused = "u"
  pattern p = "(" p ")" | "a"
  warn R forbid body:braces where count(body, p) > 0 message "m"
}
"#,
        )
        .unwrap();
        let mut interner = Interner::new();

        // Act.
        let plan = lower_source(&ast, &mut interner).unwrap();
        let Some(crate::WhereExpr::Compare { left, .. }) = &plan.rules[0].filter else {
            panic!("expected comparison filter");
        };
        let crate::WhereExpr::Count {
            steps,
            tokens,
            patterns,
            ..
        } = left.as_ref()
        else {
            panic!("expected count expression");
        };

        // Assert.
        assert!(matches!(steps.as_slice(), [crate::RuleStep::Pattern(0)]) && patterns.len() == 1 && tokens.len() == 3);
    }

    #[test]
    fn lower_source_contains_named_pattern_stores_local_pattern_table() {
        // Arrange.
        let ast = parse_definition(
            r#"
source x from "*.x" {
  pattern unused = "u"
  pattern flat = "<" ident ">"
  warn R forbid all:parens where all contains (flat) message "m"
}
"#,
        )
        .unwrap();
        let mut interner = Interner::new();

        // Act.
        let plan = lower_source(&ast, &mut interner).unwrap();
        let Some(crate::WhereExpr::Contains {
            steps,
            tokens,
            patterns,
            ..
        }) = &plan.rules[0].filter
        else {
            panic!("expected contains expression");
        };

        // Assert.
        assert!(matches!(steps.as_slice(), [crate::RuleStep::Pattern(0)]) && patterns.len() == 1 && tokens.len() == 3);
    }

    #[test]
    fn lower_source_forbid_inner_match_named_pattern_stores_local_pattern_table() {
        // Arrange.
        let ast = parse_definition(
            r#"
source x from "*.x" {
  pattern unused = "u"
  pattern p = "(" p ")" | "a"
  warn R forbid braces match (p) message "m"
}
"#,
        )
        .unwrap();
        let mut interner = Interner::new();

        // Act.
        let plan = lower_source(&ast, &mut interner).unwrap();
        let inner = plan.rules[0].inner_match.as_ref().expect("expected inner match");

        // Assert.
        assert!(
            matches!(inner.steps.as_slice(), [crate::RuleStep::Pattern(0)])
                && inner.patterns.len() == 1
                && inner.tokens.len() == 3
        );
    }

    #[test]
    fn lower_source_lookahead_and_lookbehind_produce_assertion_steps() {
        // Arrange.
        let ast = parse_definition(
            r#"source x from "*.x" { warn R forbid not preceded by "a" "b" followed by "c" message "m" }"#,
        )
        .unwrap();
        let mut interner = Interner::new();

        // Act.
        let plan = lower_source(&ast, &mut interner).unwrap();
        let steps = &plan.rules[0].steps;

        // Assert.
        assert!(
            matches!(steps[0], crate::RuleStep::Lookbehind { negated: true, .. })
                && matches!(steps[1], crate::RuleStep::Token(_))
                && matches!(steps[2], crate::RuleStep::Lookahead { negated: false, .. })
        );
    }

    #[test]
    fn lower_source_capture_inside_lookahead_returns_error() {
        // Arrange.
        let ast = parse_definition(r#"source x from "*.x" { warn R forbid "a" not followed by x:ident message "m" }"#)
            .unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(
            err.message,
            "capture 'x' is not allowed inside a lookahead/lookbehind assertion"
        );
    }

    #[test]
    fn lower_source_capture_inside_lookbehind_returns_error() {
        // Arrange.
        let ast = parse_definition(r#"source x from "*.x" { warn R forbid preceded by prev:ident "b" message "m" }"#)
            .unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(
            err.message,
            "capture 'prev' is not allowed inside a lookahead/lookbehind assertion"
        );
    }

    #[test]
    fn lower_source_count_expands_named_pattern_inside_lookahead() {
        // Arrange.
        let ast = parse_definition(
            r#"
source x from "*.x" {
  pattern guard = "if"
  warn R forbid body:braces where count(body, "allow" not followed by guard) > 0 message "m"
}
"#,
        )
        .unwrap();
        let mut interner = Interner::new();

        // Act.
        let plan = lower_source(&ast, &mut interner).unwrap();

        // Assert.
        assert!(matches!(plan.rules[0].filter, Some(crate::WhereExpr::Compare { .. })));
    }

    #[test]
    fn lower_source_quantify_empty_separator_returns_error() {
        // Arrange.
        let ast = parse_definition(
            r#"source x from "*.x" { warn R forbid body:braces where all s in body by "" (s != "") message "m" }"#,
        )
        .unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(err.message, "separator must not be empty");
    }

    #[test]
    fn lower_source_quantify_unknown_target_returns_error() {
        // Arrange.
        let ast = parse_definition(
            r#"source x from "*.x" { warn R forbid body:braces where all s in missing by ";" (s != "") message "m" }"#,
        )
        .unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(err.message, "unknown capture 'missing' in where clause");
    }

    #[test]
    fn lower_source_item_empty_separator_returns_error() {
        // Arrange.
        let ast = parse_definition(
            r#"source x from "*.x" { warn R forbid body:braces where item(body, "", 0) == "a" message "m" }"#,
        )
        .unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(err.message, "separator must not be empty");
    }

    #[test]
    fn lower_source_item_count_unknown_target_returns_error() {
        // Arrange.
        let ast = parse_definition(
            r#"source x from "*.x" { warn R forbid body:braces where item_count(missing, ";") > 0 message "m" }"#,
        )
        .unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(err.message, "unknown capture 'missing' in where clause");
    }

    #[test]
    fn lower_source_quantify_rejects_unbound_var_outside_predicate() {
        // Arrange.
        let ast = parse_definition(
            r#"
source x from "*.x" {
  warn R
    forbid body:braces
    where all s in body by ";" (s != "") && s == "a"
    message "m"
}
"#,
        )
        .unwrap();
        let mut interner = Interner::new();

        // Act.
        let err = lower_source(&ast, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(err.message, "unknown capture 's' in where clause");
    }

    #[test]
    fn reject_span_ordering_in_derive_reports_alias_and_plain_span_with_exact_location() {
        // Arrange.
        let def = r#"
source S from "**/*.s" {
  fact A match "a" id:ident
  fact B match "b" id:ident
}

derive Pair.Bad from S.A
  join S.B as r on (file.path)
  where r.span > span
"#;
        let parsed = crate::parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();

        // Act.
        let err = crate::lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap_err();

        // Assert.
        assert_eq!(err.span.slice(def), "r.span");
        assert!(err.message.contains("start") && err.message.contains("end"));
    }

    #[test]
    fn reject_span_ordering_for_plain_span_on_right_side_of_derive() {
        // Arrange.
        let def = r#"
source S from "**/*.s" {
  fact A match "a" id:ident
  fact B match "b" id:ident
}

derive Pair.Bad from S.A
  join S.B as r on (file.path)
  where "0..1" < span
"#;
        let parsed = crate::parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();

        // Act.
        let err = crate::lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap_err();

        // Assert.
        assert_eq!(err.span.slice(def), "span");
        assert!(err.message.contains("start") && err.message.contains("end"));
    }

    #[test]
    fn reject_span_ordering_for_loop_variable_in_source_and_top_level_for_each() {
        // Arrange.
        let source_def = r#"
source S from "**/*.s" {
  fact A match "a" id:ident
  info BAD for each f in A where f.span >= "1..2" message "{f.id}"
}
"#;
        let top_def = r#"
source S from "**/*.s" {
  fact A match "a" id:ident
}
info BAD for each f in S.A where f.span <= "1..2" message "{f.id}"
"#;
        let mut interner = Interner::new();
        let ast = parse_definition(source_def).unwrap();
        let parsed = crate::parse_definition_file(top_def).unwrap();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();

        // Act.
        let source_err = lower_source(&ast, &mut interner).unwrap_err();
        let top_err = crate::lower_query_rules(&parsed.query_rules, &plans, &[], &mut interner).unwrap_err();

        // Assert.
        assert_eq!(source_err.span.slice(source_def), "f.span");
        assert_eq!(top_err.span.slice(top_def), "f.span");
        assert!(top_err.message.contains("start") && top_err.message.contains("end"));
    }

    #[test]
    fn reject_span_ordering_for_parent_span_in_unless_condition() {
        // Arrange.
        let def = r#"
source S from "**/*.s" {
  fact A match "a" id:ident
  fact B match "b" id:ident
}
error BAD
  forbid S.A within S.B
  unless parent.span > "0..1"
  message "{id}"
"#;
        let parsed = crate::parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();

        // Act.
        let err = crate::lower_join_rules_with_derived(&parsed.join_rules, &plans, &[], &mut interner).unwrap_err();

        // Assert.
        assert_eq!(err.span.slice(def), "parent.span");
        assert!(err.message.contains("start") && err.message.contains("end"));
    }

    #[test]
    fn reject_span_ordering_allows_equality_join_keys_lookup_and_capture_named_span() {
        // Arrange.
        let def = r#"
source S from "**/*.s" {
  fact A match "a" id:ident {
    peer_span = lookup(matching S.B on (id), span)
  }
  fact B match "b" id:ident
  fact Own match "o" span:int {
    wide = span > 5
  }
  warn FORBID_SPAN
    forbid "x" span:int
    where span > 5
    message "{span}"
  info OWN_LOOP
    for each o in Own
    where o.span > 5
    message "{o.span}"
}

derive Pair.Same from S.A
  join S.B as r on (span)
  where r.span == span && r.span != "0..0"

info MSG
  for each p in Pair.Same
  where p.span == "0..1"
  message "{p.span}:{p.peer_span}"
"#;
        let parsed = crate::parse_definition_file(def).unwrap();
        let mut interner = Interner::new();

        // Act.
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();
        let derives = crate::lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
        let queries = crate::lower_query_rules(&parsed.query_rules, &plans, &derives, &mut interner).unwrap();

        // Assert.
        assert_eq!((plans.len(), derives.len(), queries.len()), (1, 1, 1));
    }

    #[test]
    fn lower_source_with_defines_expands_calls_in_computed_where_and_unless() {
        // Arrange.
        let def = r#"
define component_name(text) = text.lower().replace(".", "_")
define is_public(name) = name.startsWith("pub_")
define is_high(n) = n > 1

source S from "**/*.s" {
  fact Component per file {
    component = component_name(file.dir.last("/"))
  }
  fact Item match name:ident
  warn R1 forbid id:ident where is_public(id) message "m"
}

warn J require S.Item matching S.Component on (file.dir)
  unless is_public(name)
  message "m"

warn G group S.Item by (file.dir) where is_high(count()) message "m"
"#;
        let parsed = crate::parse_definition_file(def).unwrap();
        let defines = crate::DefineEnv::compile(&parsed.defines).unwrap();
        let mut interner = Interner::new();

        // Act.
        let plan = super::lower_source_with_defines(parsed.source.as_ref().unwrap(), &defines, &mut interner).unwrap();
        let joins = super::lower_join_rules_with_defines(
            &parsed.join_rules,
            std::slice::from_ref(&plan),
            &[],
            &defines,
            &mut interner,
        )
        .unwrap();
        let groups =
            crate::lower_group_rules_with_defines(&parsed.group_rules, &[plan], &[], &defines, &mut interner).unwrap();

        // Assert.
        assert_eq!(joins.len(), 1);
        assert_eq!(groups.len(), 1);
    }

    #[test]
    fn lower_source_with_defines_detects_deferred_computed_field_from_arg() {
        // Arrange.
        let def = r#"
define clean(text) = text.trim()

source S from "**/*.s" {
  fact Ref match k:ident
  fact Item match k:ident {
    peer = clean(lookup(matching S.Ref on (k), k))
  }
}
"#;
        let parsed = crate::parse_definition_file(def).unwrap();
        let defines = crate::DefineEnv::compile(&parsed.defines).unwrap();
        let mut interner = Interner::new();

        // Act.
        let plan = super::lower_source_with_defines(parsed.source.as_ref().unwrap(), &defines, &mut interner).unwrap();

        // Assert.
        assert!(plan.facts[1].computed.is_empty());
        assert_eq!(plan.facts[1].deferred_computed[0].name, "peer");
    }

    #[test]
    fn lower_source_with_defines_argument_error_points_to_call_site() {
        // Arrange.
        let def = r#"
define clean(text) = text.lower()
source S from "**/*.s" {
  fact Item per file {
    out = clean(missing_field)
  }
}
"#;
        let parsed = crate::parse_definition_file(def).unwrap();
        let defines = crate::DefineEnv::compile(&parsed.defines).unwrap();
        let mut interner = Interner::new();

        // Act.
        let err =
            super::lower_source_with_defines(parsed.source.as_ref().unwrap(), &defines, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(err.message, "unknown capture 'missing_field' in where clause");
        assert_eq!(err.span.slice(def), "missing_field");
    }

    #[test]
    fn lower_source_with_defines_evaluates_expanded_computed_field() {
        // Arrange.
        let def = r#"
define component_name(text) = text.lower().replace(".", "_")
source S from "**/*.s" {
  fact Component per file {
    component = component_name(file.dir.last("/"))
  }
}
"#;
        let parsed = crate::parse_definition_file(def).unwrap();
        let defines = crate::DefineEnv::compile(&parsed.defines).unwrap();
        let mut interner = Interner::new();
        let plan = super::lower_source_with_defines(parsed.source.as_ref().unwrap(), &defines, &mut interner).unwrap();
        let mut table = crate::SourceTable::new();
        let id = table.add("services/Billing.Api/app.s", "ok");

        // Act.
        let facts = crate::extract_facts(&plan, table.get(id)).unwrap();

        // Assert.
        assert_eq!(
            facts[0].field("component"),
            Some(&crate::Value::Str("billing_api".to_string()))
        );
    }
}
