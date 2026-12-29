// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Topological cross-fact plan and deferred rule execution.
use std::collections::{BTreeMap, HashSet};

use super::super::EvalError;
use super::super::cross_fact_cache::CrossFactCache;
use super::super::derive::{evaluate_single_derive, evaluate_union_derive_moving};
use super::super::join::META_FIELDS;
use crate::{
    CrossEvalPlan, CrossEvalStep, CrossFactCtx, DerivedJoinKind, DerivedRule, Diagnostic, EvalCtx, FactInstance,
    IgnoreRules, Interner, SourcePlan, Value, WhereExpr, collect_expr_fact_refs,
};

/// Evaluates deferred cross-fact computed fields and `derive` rules in unified topological order.
pub fn evaluate_cross_plan(
    cross_plan: &CrossEvalPlan,
    plans: &[SourcePlan],
    derives: &[DerivedRule],
    facts_by_source: &mut BTreeMap<String, Vec<FactInstance>>,
) -> Result<(), Vec<EvalError>> {
    evaluate_cross_plan_inner(cross_plan, plans, derives, facts_by_source, None)
}

/// Evaluates [`evaluate_cross_plan`] using `live_after_cross` to move dead pure-union inputs without cloning.
pub fn evaluate_cross_plan_with_liveness(
    cross_plan: &CrossEvalPlan,
    plans: &[SourcePlan],
    derives: &[DerivedRule],
    facts_by_source: &mut BTreeMap<String, Vec<FactInstance>>,
    live_after_cross: &HashSet<(String, String)>,
) -> Result<(), Vec<EvalError>> {
    evaluate_cross_plan_inner(cross_plan, plans, derives, facts_by_source, Some(live_after_cross))
}

fn evaluate_cross_plan_inner(
    cross_plan: &CrossEvalPlan,
    plans: &[SourcePlan],
    derives: &[DerivedRule],
    facts_by_source: &mut BTreeMap<String, Vec<FactInstance>>,
    live_after_cross: Option<&HashSet<(String, String)>>,
) -> Result<(), Vec<EvalError>> {
    let mut runner = CrossPlanRunner {
        plans,
        derives,
        live_after_cross,
        facts_by_source,
        cache: CrossFactCache::new(),
        errors: Vec::new(),
    };

    for (step_idx, step) in cross_plan.steps.iter().enumerate() {
        runner.execute_step(step, &cross_plan.steps[step_idx + 1..]);
    }

    if !runner.errors.is_empty() {
        return Err(runner.errors);
    }

    Ok(())
}

enum UnionInputMode {
    Borrow,
    Move,
}

struct CrossPlanRunner<'a> {
    plans: &'a [SourcePlan],
    derives: &'a [DerivedRule],
    live_after_cross: Option<&'a HashSet<(String, String)>>,
    facts_by_source: &'a mut BTreeMap<String, Vec<FactInstance>>,
    cache: CrossFactCache,
    errors: Vec<EvalError>,
}

impl CrossPlanRunner<'_> {
    fn execute_step(&mut self, step: &CrossEvalStep, remaining_steps: &[CrossEvalStep]) {
        match step {
            CrossEvalStep::FactField {
                source,
                fact,
                source_index,
                fact_index,
                field_index,
            } => {
                let computed = &self.plans[*source_index].facts[*fact_index].deferred_computed[*field_index];
                self.evaluate_deferred_field(source, fact, computed);
                self.cache.invalidate_source(source);
            }
            CrossEvalStep::Derive(index) => {
                let rule = &self.derives[*index];
                let can_move = self
                    .live_after_cross
                    .is_some_and(|external| self.can_move_union_inputs(rule, remaining_steps, external));
                let input_mode = if can_move {
                    UnionInputMode::Move
                } else {
                    UnionInputMode::Borrow
                };
                let produced = self.produce_derive_facts(rule, input_mode);
                self.facts_by_source
                    .entry(rule.output_source.clone())
                    .or_default()
                    .extend(produced);
                self.cache.invalidate_source(&rule.output_source);
            }
        }
    }

    fn produce_derive_facts(&mut self, rule: &DerivedRule, input_mode: UnionInputMode) -> Vec<FactInstance> {
        if matches!(input_mode, UnionInputMode::Borrow) {
            return evaluate_single_derive(rule, self.facts_by_source, &mut self.errors);
        }
        self.cache.invalidate_source(&rule.left_source);
        for (src, _) in &rule.unions {
            self.cache.invalidate_source(src);
        }
        evaluate_union_derive_moving(rule, self.facts_by_source)
    }

    fn can_move_union_inputs(
        &self,
        rule: &DerivedRule,
        remaining_steps: &[CrossEvalStep],
        external_live: &HashSet<(String, String)>,
    ) -> bool {
        if rule.kind != DerivedJoinKind::Union || rule.filter.is_some() || !rule.computed.is_empty() {
            return false;
        }
        let Some(inputs) = collect_unique_union_inputs(rule) else {
            return false;
        };
        if inputs
            .iter()
            .any(|&(src, fact)| external_live.contains(&(src.to_string(), fact.to_string())))
        {
            return false;
        }
        let later_refs = collect_later_step_refs(remaining_steps, self.plans, self.derives);
        !inputs
            .iter()
            .any(|&(src, fact)| later_refs.contains(&(src.to_string(), fact.to_string())))
    }

    fn evaluate_deferred_field(&mut self, source_name: &str, fact_name: &str, computed: &crate::ComputedField) {
        let Some(source_facts) = self.facts_by_source.get(source_name) else {
            return;
        };

        let ctx = DeferredFieldCtx {
            source_name,
            fact_name,
            computed,
            source_facts,
            facts_by_source: self.facts_by_source,
            cache: &self.cache,
        };
        let updates = compute_deferred_updates(&ctx, &mut self.errors);
        if let Some(source_facts) = self.facts_by_source.get_mut(source_name) {
            for (idx, value) in updates {
                source_facts[idx].set_field(computed.name.clone(), value);
            }
        }
    }
}

fn collect_unique_union_inputs(rule: &DerivedRule) -> Option<HashSet<(&str, &str)>> {
    let mut inputs = HashSet::new();
    if !inputs.insert((rule.left_source.as_str(), rule.left_fact.as_str())) {
        return None;
    }
    for (src, fact) in &rule.unions {
        if !inputs.insert((src.as_str(), fact.as_str())) {
            return None;
        }
    }
    Some(inputs)
}

fn collect_later_step_refs(
    remaining_steps: &[CrossEvalStep],
    plans: &[SourcePlan],
    derives: &[DerivedRule],
) -> HashSet<(String, String)> {
    let mut later_refs = HashSet::new();
    for step in remaining_steps {
        record_step_refs(step, plans, derives, &mut later_refs);
    }
    later_refs
}

fn record_step_refs(
    step: &CrossEvalStep,
    plans: &[SourcePlan],
    derives: &[DerivedRule],
    later_refs: &mut HashSet<(String, String)>,
) {
    match step {
        CrossEvalStep::FactField {
            source,
            fact,
            source_index,
            fact_index,
            field_index,
        } => {
            later_refs.insert((source.clone(), fact.clone()));
            let computed = &plans[*source_index].facts[*fact_index].deferred_computed[*field_index];
            collect_expr_fact_refs(&computed.expr, later_refs);
        }
        CrossEvalStep::Derive(index) => {
            let next = &derives[*index];
            later_refs.insert((next.left_source.clone(), next.left_fact.clone()));
            if !next.right_source.is_empty() {
                later_refs.insert((next.right_source.clone(), next.right_fact.clone()));
            }
            for (src, fact) in &next.unions {
                later_refs.insert((src.clone(), fact.clone()));
            }
            if let Some(filter) = &next.filter {
                collect_expr_fact_refs(filter, later_refs);
            }
            for computed in &next.computed {
                collect_expr_fact_refs(&computed.expr, later_refs);
            }
        }
    }
}

struct DeferredFieldCtx<'a> {
    source_name: &'a str,
    fact_name: &'a str,
    computed: &'a crate::ComputedField,
    source_facts: &'a [FactInstance],
    facts_by_source: &'a BTreeMap<String, Vec<FactInstance>>,
    cache: &'a CrossFactCache,
}

fn compute_deferred_updates(field_ctx: &DeferredFieldCtx<'_>, errors: &mut Vec<EvalError>) -> Vec<(usize, Value)> {
    let mut updates = Vec::new();
    let empty_caps = BTreeMap::new();
    let mut ref_set = std::collections::BTreeSet::new();
    let needed_refs: Option<Vec<String>> = field_ctx
        .computed
        .expr
        .collect_deferred_value_refs(&mut ref_set)
        .then(|| ref_set.into_iter().collect());
    let mut values = BTreeMap::new();

    for (idx, fact) in field_ctx.source_facts.iter().enumerate() {
        if fact.fact_name != field_ctx.fact_name {
            continue;
        }
        let eval_values = populate_deferred_values(fact, needed_refs.as_deref(), &mut values);
        if let Some(value) = eval_deferred_fact(field_ctx, fact, eval_values, &empty_caps, errors) {
            updates.push((idx, value));
        }
    }

    updates
}

fn eval_deferred_fact(
    field_ctx: &DeferredFieldCtx<'_>,
    fact: &FactInstance,
    eval_values: Option<&BTreeMap<String, Value>>,
    empty_caps: &BTreeMap<String, crate::Span>,
    errors: &mut Vec<EvalError>,
) -> Option<Value> {
    let ctx = EvalCtx {
        captures: empty_caps,
        values: eval_values,
        source: "",
        ignore: IgnoreRules::default(),
        patterns: &[],
        cross_facts: Some(CrossFactCtx {
            facts_by_source: field_ctx.facts_by_source,
            current_source: field_ctx.source_name,
            current_fact: fact,
            cache: field_ctx.cache,
        }),
    };
    match field_ctx.computed.expr.eval_with(ctx) {
        Ok(value) => Some(value),
        Err(message) => {
            errors.push(EvalError::for_subject(
                fact.file_path.to_string(),
                fact.span,
                format!("{}.{}", field_ctx.fact_name, field_ctx.computed.name),
                message,
            ));
            None
        }
    }
}

fn populate_deferred_values<'a>(
    fact: &FactInstance,
    needed_refs: Option<&[String]>,
    values: &'a mut BTreeMap<String, Value>,
) -> Option<&'a BTreeMap<String, Value>> {
    values.clear();
    match needed_refs {
        Some([]) => None,
        Some(refs) => {
            insert_named_values(fact, refs, values);
            Some(values)
        }
        None => {
            insert_all_fact_values(fact, values);
            Some(values)
        }
    }
}

fn insert_named_values(fact: &FactInstance, refs: &[String], values: &mut BTreeMap<String, Value>) {
    for name in refs {
        if let Some(val) = fact.get(name) {
            values.insert(name.clone(), val);
        }
    }
}

fn insert_all_fact_values(fact: &FactInstance, values: &mut BTreeMap<String, Value>) {
    for (name, val) in &fact.fields {
        values.insert(name.clone(), val.clone());
    }
    for meta in META_FIELDS {
        if let Some(val) = fact.get(meta) {
            values.insert(meta.to_string(), val);
        }
    }
}

/// Evaluates source-scoped `for each` rules that were deferred until cross-fact computed fields finished.
pub fn evaluate_deferred_fact_rules(
    plans: &[SourcePlan],
    interner: &Interner,
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
) -> Result<Vec<Diagnostic>, Vec<EvalError>> {
    let mut diagnostics = Vec::new();
    let mut errors = Vec::new();
    let empty_caps = BTreeMap::new();
    let cache = CrossFactCache::new();
    let env = DeferredRuleEnv {
        facts_by_source,
        cache: &cache,
        empty_caps: &empty_caps,
    };

    for plan in plans {
        let source_name = interner.resolve(plan.name);
        let Some(all_facts) = facts_by_source.get(source_name) else {
            continue;
        };

        for rule in plan.fact_rules.iter().filter(|rule| rule.deferred) {
            let runner = DeferredRuleRunner {
                source_name,
                rule,
                env: &env,
            };
            runner.evaluate(all_facts, &mut diagnostics, &mut errors);
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(diagnostics)
}

struct DeferredRuleEnv<'a> {
    facts_by_source: &'a BTreeMap<String, Vec<FactInstance>>,
    cache: &'a CrossFactCache,
    empty_caps: &'a BTreeMap<String, crate::Span>,
}

struct DeferredRuleRunner<'a> {
    source_name: &'a str,
    rule: &'a crate::FactRule,
    env: &'a DeferredRuleEnv<'a>,
}

impl DeferredRuleRunner<'_> {
    fn evaluate(&self, all_facts: &[FactInstance], diagnostics: &mut Vec<Diagnostic>, errors: &mut Vec<EvalError>) {
        let mut matching: Vec<&FactInstance> = all_facts
            .iter()
            .filter(|fact| fact.fact_name == self.rule.fact_name && !self.rule.is_excluded(&fact.file_path))
            .collect();
        matching.sort_by(|a, b| {
            a.file_path
                .cmp(&b.file_path)
                .then_with(|| a.span.start.cmp(&b.span.start))
        });

        for fact in matching {
            let values = collect_deferred_rule_values(&self.rule.var, fact);
            let passed = self
                .rule
                .filter
                .as_ref()
                .is_none_or(|filter| self.filter_matches(fact, filter, &values, errors));
            if !passed {
                continue;
            }
            diagnostics.push(Diagnostic {
                rule_id: self.rule.id,
                severity: self.rule.severity,
                location: Some(crate::DiagnosticLocation {
                    source: fact.source_id,
                    span: fact.span,
                }),
                message: self.rule.message.render_values(&values),
                why: self.rule.why.as_ref().map(|tpl| tpl.render_values(&values)),
            });
        }
    }

    fn filter_matches(
        &self,
        fact: &FactInstance,
        filter: &WhereExpr,
        values: &BTreeMap<String, Value>,
        errors: &mut Vec<EvalError>,
    ) -> bool {
        let ctx = EvalCtx {
            captures: self.env.empty_caps,
            values: Some(values),
            source: "",
            ignore: IgnoreRules::default(),
            patterns: &[],
            cross_facts: Some(CrossFactCtx {
                facts_by_source: self.env.facts_by_source,
                current_source: self.source_name,
                current_fact: fact,
                cache: self.env.cache,
            }),
        };

        match filter.try_matches_with(ctx) {
            Ok(passed) => passed,
            Err(message) => {
                errors.push(EvalError::for_rule(
                    fact.file_path.to_string(),
                    fact.span,
                    self.rule.id,
                    message,
                ));
                false
            }
        }
    }
}

fn collect_deferred_rule_values(var: &str, fact: &FactInstance) -> BTreeMap<String, Value> {
    let mut values = BTreeMap::new();
    for meta in META_FIELDS {
        if let Some(val) = fact.get(meta) {
            values.insert(format!("{var}.{meta}"), val);
        }
    }
    for (name, val) in &fact.fields {
        values.insert(format!("{var}.{name}"), val.clone());
    }

    values
}
