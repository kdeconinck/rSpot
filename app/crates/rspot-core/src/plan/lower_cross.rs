// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Validates cross-fact expression references and topologically orders deferred fields and `derive` rules.
use std::collections::{BTreeMap, BTreeSet};

use super::lower_derive::find_fact_fields;
use super::{
    CrossFactQuery, DerivedRule, ErrorOrigin, LocatedLowerError, LowerError, ResolveQuery, SourcePlan, WhereExpr,
};

use crate::{FactRefAst, Interner, Span};

/// One evaluation step in the unified post-extraction cross-fact dependency graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrossEvalStep {
    /// Evaluates one deferred cross-fact computed field on a source fact.
    FactField {
        /// Owning source name.
        source: String,

        /// Owning fact name.
        fact: String,

        /// Index of the source plan in `plans`.
        source_index: usize,

        /// Index of the fact definition in `plans[source_index].facts`.
        fact_index: usize,

        /// Index of the deferred field in `def.deferred_computed`.
        field_index: usize,
    },

    /// Evaluates one top-level `derive` join rule at `derives[index]`.
    Derive(usize),
}

/// Topologically ordered evaluation plan covering deferred fact computed fields and `derive` rules.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CrossEvalPlan {
    /// Steps ordered so every dependency finishes before its consumers.
    pub steps: Vec<CrossEvalStep>,

    /// For each step index in `steps`, the deduplicated indices of prerequisite steps in `steps`.
    pub dependencies: Vec<Vec<usize>>,
}

impl CrossEvalPlan {
    /// Returns `true` when there are no deferred cross-fact computed fields and no `derive` rules.
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }
}

/// Node metadata used while building dependency edges and reporting cycle errors.
struct NodeMeta {
    step: CrossEvalStep,
    label: String,
    span: Span,
}

impl NodeMeta {
    fn origin(&self) -> ErrorOrigin {
        match self.step {
            CrossEvalStep::FactField { source_index, .. } => ErrorOrigin::Source(source_index),
            CrossEvalStep::Derive(idx) => ErrorOrigin::Derive(idx),
        }
    }
}

/// Validates every cross-fact reference across `plans` and `derives` and returns their evaluation order.
pub fn lower_cross_fact_plan(
    plans: &[SourcePlan],
    derives: &[DerivedRule],
    interner: &Interner,
) -> Result<CrossEvalPlan, LowerError> {
    lower_cross_fact_plan_located(plans, derives, interner).map_err(|err| err.error)
}

/// Validates cross-fact references and reports the originating source plan or derive rule on error.
pub fn lower_cross_fact_plan_located(
    plans: &[SourcePlan],
    derives: &[DerivedRule],
    interner: &Interner,
) -> Result<CrossEvalPlan, LocatedLowerError> {
    let mut nodes: Vec<NodeMeta> = Vec::new();
    let mut deferred_index: BTreeMap<(String, String, String), usize> = BTreeMap::new();
    let mut derive_index: BTreeMap<(String, String), usize> = BTreeMap::new();

    collect_source_cross_nodes(plans, derives, interner, &mut nodes, &mut deferred_index)?;
    collect_derive_cross_nodes(plans, derives, interner, &mut nodes, &mut derive_index)?;

    let mut deps: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    build_deferred_deps(plans, &nodes, &deferred_index, &derive_index, &mut deps);
    build_derive_deps(derives, &deferred_index, &derive_index, &mut deps);

    let order = topo_sort_nodes(&nodes, &deps)?;
    let dependencies = remap_dependencies(&order, &deps);

    Ok(CrossEvalPlan {
        steps: order.into_iter().map(|idx| nodes[idx].step.clone()).collect(),
        dependencies,
    })
}

fn collect_source_cross_nodes(
    plans: &[SourcePlan],
    derives: &[DerivedRule],
    interner: &Interner,
    nodes: &mut Vec<NodeMeta>,
    deferred_index: &mut BTreeMap<(String, String, String), usize>,
) -> Result<(), LocatedLowerError> {
    for (source_index, plan) in plans.iter().enumerate() {
        let origin = ErrorOrigin::Source(source_index);
        let source_name = interner.resolve(plan.name).to_string();

        for (fact_index, def) in plan.facts.iter().enumerate() {
            collect_fact_deferred_nodes(
                def,
                (source_index, fact_index, &source_name),
                plans,
                derives,
                interner,
                nodes,
                deferred_index,
            )?;
        }

        validate_fact_rule_filters(&plan.fact_rules, origin, plans, derives, interner)?;
    }

    Ok(())
}

fn collect_fact_deferred_nodes(
    def: &super::FactDef,
    loc: (usize, usize, &str),
    plans: &[SourcePlan],
    derives: &[DerivedRule],
    interner: &Interner,
    nodes: &mut Vec<NodeMeta>,
    deferred_index: &mut BTreeMap<(String, String, String), usize>,
) -> Result<(), LocatedLowerError> {
    let (source_index, fact_index, source_name) = loc;
    let origin = ErrorOrigin::Source(source_index);

    for (field_index, field) in def.deferred_computed.iter().enumerate() {
        validate_expr_cross_refs(&field.expr, plans, derives, interner)
            .map_err(|err| LocatedLowerError::new(origin, err))?;

        let span = first_cross_span(&field.expr).unwrap_or(Span::new(0, 0));

        deferred_index.insert(
            (source_name.to_string(), def.name.clone(), field.name.clone()),
            nodes.len(),
        );

        nodes.push(NodeMeta {
            step: CrossEvalStep::FactField {
                source: source_name.to_string(),
                fact: def.name.clone(),
                source_index,
                fact_index,
                field_index,
            },
            label: format!("{source_name}.{}.{}", def.name, field.name),
            span,
        });
    }

    Ok(())
}

fn validate_fact_rule_filters(
    rules: &[super::FactRule],
    origin: ErrorOrigin,
    plans: &[SourcePlan],
    derives: &[DerivedRule],
    interner: &Interner,
) -> Result<(), LocatedLowerError> {
    for rule in rules {
        let Some(filter) = &rule.filter else {
            continue;
        };

        validate_expr_cross_refs(filter, plans, derives, interner)
            .map_err(|err| LocatedLowerError::new(origin, err))?;
    }

    Ok(())
}

fn collect_derive_cross_nodes(
    plans: &[SourcePlan],
    derives: &[DerivedRule],
    interner: &Interner,
    nodes: &mut Vec<NodeMeta>,
    derive_index: &mut BTreeMap<(String, String), usize>,
) -> Result<(), LocatedLowerError> {
    for (idx, rule) in derives.iter().enumerate() {
        let origin = ErrorOrigin::Derive(idx);

        if let Some(filter) = &rule.filter {
            validate_expr_cross_refs(filter, plans, derives, interner)
                .map_err(|err| LocatedLowerError::new(origin, err))?;
        }

        for field in &rule.computed {
            validate_expr_cross_refs(&field.expr, plans, derives, interner)
                .map_err(|err| LocatedLowerError::new(origin, err))?;
        }

        derive_index.insert((rule.output_source.clone(), rule.output_fact.clone()), nodes.len());
        nodes.push(NodeMeta {
            step: CrossEvalStep::Derive(idx),
            label: format!("{}.{}", rule.output_source, rule.output_fact),
            span: Span::new(0, 0),
        });
    }

    Ok(())
}

fn remap_dependencies(order: &[usize], deps: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut node_to_step = vec![0usize; order.len()];

    for (step_idx, &node_idx) in order.iter().enumerate() {
        node_to_step[node_idx] = step_idx;
    }

    order
        .iter()
        .map(|&node_idx| {
            let unique: BTreeSet<usize> = deps[node_idx].iter().map(|&dep| node_to_step[dep]).collect();

            unique.into_iter().collect()
        })
        .collect()
}

/// Validates every [`CrossFactQuery`] inside `expr` against `plans` and `derives`.
pub(super) fn validate_expr_cross_refs(
    expr: &WhereExpr,
    plans: &[SourcePlan],
    derives: &[DerivedRule],
    interner: &Interner,
) -> Result<(), LowerError> {
    match expr {
        WhereExpr::ExistsFact { query } | WhereExpr::CountFact { query } => {
            validate_query_target(query, plans, derives, interner)?;

            Ok(())
        }
        WhereExpr::SumFact {
            query,
            field,
            field_span,
        }
        | WhereExpr::LookupFact {
            query,
            field,
            field_span,
        } => validate_lookup_target(query, field, *field_span, plans, derives, interner),
        WhereExpr::Resolve { text, query } => validate_resolve_target(text, query, plans, derives, interner),
        WhereExpr::Not(inner) => validate_expr_cross_refs(inner, plans, derives, interner),
        WhereExpr::Compare { left, right, .. }
        | WhereExpr::And(left, right)
        | WhereExpr::Or(left, right)
        | WhereExpr::Concat(left, right)
        | WhereExpr::Sub(left, right) => {
            validate_expr_cross_refs(left, plans, derives, interner)?;

            validate_expr_cross_refs(right, plans, derives, interner)
        }
        WhereExpr::In { value, items, .. } => {
            validate_expr_cross_refs(value, plans, derives, interner)?;

            validate_cross_slice(items, plans, derives, interner)
        }
        WhereExpr::Call { receiver, args, .. } => {
            validate_expr_cross_refs(receiver, plans, derives, interner)?;

            validate_cross_slice(args, plans, derives, interner)
        }
        WhereExpr::Quantify { predicate, .. } | WhereExpr::QuantifyPattern { predicate, .. } => {
            validate_expr_cross_refs(predicate, plans, derives, interner)
        }
        WhereExpr::Item { index, .. } => validate_expr_cross_refs(index, plans, derives, interner),
        _ => Ok(()),
    }
}

fn validate_lookup_target(
    query: &CrossFactQuery,
    field: &str,
    field_span: Span,
    plans: &[SourcePlan],
    derives: &[DerivedRule],
    interner: &Interner,
) -> Result<(), LowerError> {
    let fields = validate_query_target(query, plans, derives, interner)?;

    if !fields.contains(field) {
        return Err(LowerError::new(
            format!("unknown field '{field}' on '{}.{}'", query.source, query.fact),
            field_span,
        ));
    }

    Ok(())
}

fn validate_resolve_target(
    text: &WhereExpr,
    query: &ResolveQuery,
    plans: &[SourcePlan],
    derives: &[DerivedRule],
    interner: &Interner,
) -> Result<(), LowerError> {
    validate_expr_cross_refs(text, plans, derives, interner)?;
    let fact_ref = FactRefAst {
        source_name: query.source.clone(),
        fact_name: query.fact.clone(),
        span: query.span,
    };

    let fields = find_fact_fields(plans, derives, interner, &fact_ref)?;

    if !fields.contains(&query.key) {
        return Err(LowerError::new(
            format!("unknown join key '{}' on '{}.{}'", query.key, query.source, query.fact),
            query.key_span,
        ));
    }

    if !fields.contains(&query.value) {
        return Err(LowerError::new(
            format!("unknown field '{}' on '{}.{}'", query.value, query.source, query.fact),
            query.value_span,
        ));
    }

    Ok(())
}

fn validate_cross_slice(
    exprs: &[WhereExpr],
    plans: &[SourcePlan],
    derives: &[DerivedRule],
    interner: &Interner,
) -> Result<(), LowerError> {
    for expr in exprs {
        validate_expr_cross_refs(expr, plans, derives, interner)?;
    }

    Ok(())
}

fn validate_query_target(
    query: &CrossFactQuery,
    plans: &[SourcePlan],
    derives: &[DerivedRule],
    interner: &Interner,
) -> Result<BTreeSet<String>, LowerError> {
    let fact_ref = FactRefAst {
        source_name: query.source.clone(),
        fact_name: query.fact.clone(),
        span: query.span,
    };

    let fields = find_fact_fields(plans, derives, interner, &fact_ref)?;

    for pair in &query.on {
        if !fields.contains(&pair.right) {
            return Err(LowerError::new(
                format!("unknown join key '{}' on '{}.{}'", pair.right, query.source, query.fact),
                query.span,
            ));
        }
    }

    Ok(fields)
}

fn build_deferred_deps(
    plans: &[SourcePlan],
    nodes: &[NodeMeta],
    deferred_index: &BTreeMap<(String, String, String), usize>,
    derive_index: &BTreeMap<(String, String), usize>,
    deps: &mut [Vec<usize>],
) {
    let indices = DepIndices {
        deferred: deferred_index,
        derive: derive_index,
    };

    for (node_id, meta) in nodes.iter().enumerate() {
        let CrossEvalStep::FactField {
            source,
            fact,
            source_index,
            fact_index,
            field_index,
        } = &meta.step
        else {
            continue;
        };

        let expr = &plans[*source_index].facts[*fact_index].deferred_computed[*field_index].expr;

        add_deferred_field_deps(node_id, (source, fact), expr, &indices, &mut deps[node_id]);
    }
}

struct DepIndices<'a> {
    deferred: &'a BTreeMap<(String, String, String), usize>,
    derive: &'a BTreeMap<(String, String), usize>,
}

fn add_deferred_field_deps(
    _node_id: usize,
    owner: (&str, &str),
    expr: &WhereExpr,
    indices: &DepIndices<'_>,
    out: &mut Vec<usize>,
) {
    let (source, fact) = owner;
    let mut captures = BTreeSet::new();
    let mut queries = Vec::new();
    let mut resolves = Vec::new();

    collect_expr_deps(expr, &mut captures, &mut queries, &mut resolves);

    for cap in captures {
        push_deferred_dep(indices.deferred, source, fact, &cap, out);
    }

    for (query, lookup_field) in queries {
        add_query_deps(Some(owner), query, lookup_field, indices, out);
    }

    for query in resolves {
        add_resolve_deps_vec(query, indices, out);
    }
}

fn push_deferred_dep(
    deferred_index: &BTreeMap<(String, String, String), usize>,
    source: &str,
    fact: &str,
    field: &str,
    out: &mut Vec<usize>,
) {
    if let Some(&dep) = deferred_index.get(&(source.to_string(), fact.to_string(), field.to_string())) {
        out.push(dep);
    }
}

fn add_query_deps(
    owner: Option<(&str, &str)>,
    query: &CrossFactQuery,
    lookup_field: Option<&str>,
    indices: &DepIndices<'_>,
    out: &mut Vec<usize>,
) {
    if let Some(&dep) = indices.derive.get(&(query.source.clone(), query.fact.clone())) {
        out.push(dep);
    }

    for pair in &query.on {
        if let Some((source, fact)) = owner {
            push_deferred_dep(indices.deferred, source, fact, &pair.left, out);
        }

        push_deferred_dep(indices.deferred, &query.source, &query.fact, &pair.right, out);
    }

    if let Some(field) = lookup_field {
        push_deferred_dep(indices.deferred, &query.source, &query.fact, field, out);
    }
}

fn add_resolve_deps_vec(query: &ResolveQuery, indices: &DepIndices<'_>, out: &mut Vec<usize>) {
    if let Some(&dep) = indices.derive.get(&(query.source.clone(), query.fact.clone())) {
        out.push(dep);
    }

    push_deferred_dep(indices.deferred, &query.source, &query.fact, &query.key, out);
    push_deferred_dep(indices.deferred, &query.source, &query.fact, &query.value, out);
}

fn build_derive_deps(
    derives: &[DerivedRule],
    deferred_index: &BTreeMap<(String, String, String), usize>,
    derive_index: &BTreeMap<(String, String), usize>,
    deps: &mut [Vec<usize>],
) {
    let indices = DepIndices {
        deferred: deferred_index,
        derive: derive_index,
    };

    for rule in derives {
        let node_id = derive_index[&(rule.output_source.clone(), rule.output_fact.clone())];

        add_derive_input_deps(rule, &indices, &mut deps[node_id]);
        add_derive_expr_deps(rule, &indices, &mut deps[node_id]);
    }
}

fn add_derive_input_deps(rule: &DerivedRule, indices: &DepIndices<'_>, out: &mut Vec<usize>) {
    if let Some(&dep) = indices.derive.get(&(rule.left_source.clone(), rule.left_fact.clone())) {
        out.push(dep);
    }

    if rule.kind == crate::DerivedJoinKind::Union {
        for union_ref in &rule.unions {
            if let Some(&dep) = indices.derive.get(union_ref) {
                out.push(dep);
            }
        }
    } else if rule.kind != crate::DerivedJoinKind::Transitive
        && let Some(&dep) = indices
            .derive
            .get(&(rule.right_source.clone(), rule.right_fact.clone()))
    {
        out.push(dep);
    }
    // Wait for any deferred computed field on left, right, or union inputs since derive copies all fields.
    for ((src, fact, _), &dep) in indices.deferred {
        let is_left = src == &rule.left_source && fact == &rule.left_fact;
        let is_right =
            rule.kind != crate::DerivedJoinKind::Union && src == &rule.right_source && fact == &rule.right_fact;
        let is_union = rule.unions.iter().any(|(u_src, u_fact)| src == u_src && fact == u_fact);

        if is_left || is_right || is_union {
            out.push(dep);
        }
    }
}

fn add_derive_expr_deps(rule: &DerivedRule, indices: &DepIndices<'_>, out: &mut Vec<usize>) {
    let mut queries = Vec::new();
    let mut captures = BTreeSet::new();
    let mut resolves = Vec::new();

    if let Some(filter) = &rule.filter {
        collect_expr_deps(filter, &mut captures, &mut queries, &mut resolves);
    }

    for field in &rule.computed {
        collect_expr_deps(&field.expr, &mut captures, &mut queries, &mut resolves);
    }

    for (query, lookup_field) in queries {
        add_query_deps(None, query, lookup_field, indices, out);
    }

    for query in resolves {
        add_resolve_deps_vec(query, indices, out);
    }
}

/// Inserts every `(source, fact)` pair referenced by cross-fact queries or `resolve(...)` inside `expr`.
pub fn collect_expr_fact_refs(expr: &WhereExpr, out: &mut std::collections::HashSet<(String, String)>) {
    let mut captures = BTreeSet::new();
    let mut queries = Vec::new();
    let mut resolves = Vec::new();

    collect_expr_deps(expr, &mut captures, &mut queries, &mut resolves);

    for (query, _) in queries {
        out.insert((query.source.clone(), query.fact.clone()));
    }

    for resolve in resolves {
        out.insert((resolve.source.clone(), resolve.fact.clone()));
    }
}

fn collect_expr_deps<'a>(
    expr: &'a WhereExpr,
    captures: &mut BTreeSet<String>,
    queries: &mut Vec<(&'a CrossFactQuery, Option<&'a str>)>,
    resolves: &mut Vec<&'a ResolveQuery>,
) {
    match expr {
        WhereExpr::Capture(name) => {
            captures.insert(name.clone());
        }
        WhereExpr::ExistsFact { query } | WhereExpr::CountFact { query } => {
            queries.push((query, None));
        }
        WhereExpr::SumFact { query, field, .. } | WhereExpr::LookupFact { query, field, .. } => {
            queries.push((query, Some(field.as_str())));
        }
        WhereExpr::Resolve { text, query } => {
            collect_expr_deps(text, captures, queries, resolves);
            resolves.push(query);
        }
        WhereExpr::Format(template) => {
            for name in template.placeholder_names() {
                captures.insert(name.to_string());
            }
        }
        WhereExpr::Not(inner) => collect_expr_deps(inner, captures, queries, resolves),
        WhereExpr::Compare { left, right, .. }
        | WhereExpr::And(left, right)
        | WhereExpr::Or(left, right)
        | WhereExpr::Concat(left, right)
        | WhereExpr::Sub(left, right) => {
            collect_expr_deps(left, captures, queries, resolves);
            collect_expr_deps(right, captures, queries, resolves);
        }
        WhereExpr::In { value, items, .. } => {
            collect_expr_deps(value, captures, queries, resolves);
            collect_expr_deps_slice(items, captures, queries, resolves);
        }
        WhereExpr::Call { receiver, args, .. } => {
            collect_expr_deps(receiver, captures, queries, resolves);
            collect_expr_deps_slice(args, captures, queries, resolves);
        }
        WhereExpr::Quantify { predicate, .. } | WhereExpr::QuantifyPattern { predicate, .. } => {
            collect_expr_deps(predicate, captures, queries, resolves)
        }
        WhereExpr::Item { index, .. } => collect_expr_deps(index, captures, queries, resolves),
        _ => {}
    }
}

fn collect_expr_deps_slice<'a>(
    exprs: &'a [WhereExpr],
    captures: &mut BTreeSet<String>,
    queries: &mut Vec<(&'a CrossFactQuery, Option<&'a str>)>,
    resolves: &mut Vec<&'a ResolveQuery>,
) {
    for expr in exprs {
        collect_expr_deps(expr, captures, queries, resolves);
    }
}

fn first_cross_span(expr: &WhereExpr) -> Option<Span> {
    match expr {
        WhereExpr::ExistsFact { query }
        | WhereExpr::CountFact { query }
        | WhereExpr::SumFact { query, .. }
        | WhereExpr::LookupFact { query, .. } => Some(query.span),
        WhereExpr::Resolve { query, .. } => Some(query.span),
        WhereExpr::Not(inner) => first_cross_span(inner),
        WhereExpr::Compare { left, right, .. }
        | WhereExpr::And(left, right)
        | WhereExpr::Or(left, right)
        | WhereExpr::Concat(left, right)
        | WhereExpr::Sub(left, right) => first_cross_span(left).or_else(|| first_cross_span(right)),
        WhereExpr::In { value, items, .. } => {
            first_cross_span(value).or_else(|| items.iter().find_map(first_cross_span))
        }
        WhereExpr::Call { receiver, args, .. } => {
            first_cross_span(receiver).or_else(|| args.iter().find_map(first_cross_span))
        }
        WhereExpr::Quantify { predicate, .. } | WhereExpr::QuantifyPattern { predicate, .. } => {
            first_cross_span(predicate)
        }
        WhereExpr::Item { index, .. } => first_cross_span(index),
        WhereExpr::String(_)
        | WhereExpr::Int(_)
        | WhereExpr::Bool(_)
        | WhereExpr::Capture(_)
        | WhereExpr::Contains { .. }
        | WhereExpr::Count { .. }
        | WhereExpr::ItemCount { .. }
        | WhereExpr::HasComment { .. }
        | WhereExpr::Format(_) => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum VisitState {
    Unvisited,
    Visiting,
    Visited,
}

fn topo_sort_nodes(nodes: &[NodeMeta], deps: &[Vec<usize>]) -> Result<Vec<usize>, LocatedLowerError> {
    let mut state = vec![VisitState::Unvisited; nodes.len()];
    let mut order = Vec::with_capacity(nodes.len());

    for idx in 0..nodes.len() {
        if state[idx] == VisitState::Unvisited {
            visit_node(idx, nodes, deps, &mut state, &mut order)?;
        }
    }

    Ok(order)
}

fn visit_node(
    idx: usize,
    nodes: &[NodeMeta],
    deps: &[Vec<usize>],
    state: &mut [VisitState],
    order: &mut Vec<usize>,
) -> Result<(), LocatedLowerError> {
    state[idx] = VisitState::Visiting;

    for &dep in &deps[idx] {
        if state[dep] == VisitState::Visiting {
            return Err(LocatedLowerError::new(
                nodes[idx].origin(),
                LowerError::new(
                    format!(
                        "cyclic cross-fact computed field dependency involving '{}'",
                        nodes[idx].label
                    ),
                    nodes[idx].span,
                ),
            ));
        }

        if state[dep] == VisitState::Unvisited {
            visit_node(dep, nodes, deps, state, order)?;
        }
    }

    state[idx] = VisitState::Visited;
    order.push(idx);

    Ok(())
}
