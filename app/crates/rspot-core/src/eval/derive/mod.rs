// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Derived fact rule evaluation (`join`, `left join`, `transitive`, `union`).
mod query;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use super::EvalError;
use super::cross_fact_cache::{CrossFactCache, value_to_key};
use super::join::META_FIELDS;
use crate::{CrossFactCtx, DerivedJoinKind, DerivedRule, EvalCtx, FactInstance, IgnoreRules, Value, WhereExpr};

pub use query::evaluate_queries;

/// Evaluates `derived_rules` in topological order, appending derived facts into `facts_by_source`.
pub fn evaluate_derives(
    derived_rules: &[DerivedRule],
    facts_by_source: &mut BTreeMap<String, Vec<FactInstance>>,
) -> Result<(), Vec<EvalError>> {
    let mut errors = Vec::new();

    for rule in derived_rules {
        let produced = evaluate_single_derive(rule, facts_by_source, &mut errors);

        facts_by_source
            .entry(rule.output_source.clone())
            .or_default()
            .extend(produced);
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(())
}

pub(super) fn evaluate_single_derive(
    rule: &DerivedRule,
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
    errors: &mut Vec<EvalError>,
) -> Vec<FactInstance> {
    if rule.kind == DerivedJoinKind::Transitive {
        return evaluate_transitive_derive(rule, facts_by_source, errors);
    }

    if rule.kind == DerivedJoinKind::Union {
        return evaluate_union_derive(rule, facts_by_source, errors);
    }

    let Some(left_all) = facts_by_source.get(&rule.left_source) else {
        return Vec::new();
    };

    let empty = Vec::new();
    let right_all = facts_by_source.get(&rule.right_source).unwrap_or(&empty);

    let right_keys: Vec<&str> = rule.on.iter().map(|pair| pair.right.as_str()).collect();
    let left_keys: Vec<&str> = rule.on.iter().map(|pair| pair.left.as_str()).collect();
    let left_facts = sorted_facts(left_all, &rule.left_fact);
    let left_key_values: Vec<Option<Vec<String>>> = left_facts
        .iter()
        .map(|left| extract_key_values(left, &left_keys, rule, errors))
        .collect();

    let needed_keys: HashSet<&[String]> = left_key_values.iter().filter_map(|key| key.as_deref()).collect();
    let right_index = build_filtered_right_index(right_all, &rule.right_fact, &right_keys, &needed_keys, rule, errors);

    let mut produced = Vec::new();
    let cache = CrossFactCache::new();
    let filter_keys = derive_filter_keys(rule);
    let mut filter_values = BTreeMap::new();
    let mut ctx = DeriveEmitCtx {
        build: DeriveBuildCtx {
            rule,
            current_source: &rule.left_source,
            facts_by_source,
            cache: &cache,
        },
        filter_keys: &filter_keys,
        filter_values: &mut filter_values,
    };

    for (left, maybe_key) in left_facts.into_iter().zip(left_key_values) {
        let Some(key) = maybe_key else {
            continue;
        };

        emit_join_matches(&mut ctx, left, right_index.get(key.as_slice()), &mut produced, errors);
    }

    produced
}

fn sorted_facts<'a>(all: &'a [FactInstance], fact_name: &str) -> Vec<&'a FactInstance> {
    let mut facts: Vec<&FactInstance> = all.iter().filter(|fact| fact.fact_name == fact_name).collect();

    facts.sort_by(|a, b| {
        a.file_path
            .cmp(&b.file_path)
            .then_with(|| a.span.start.cmp(&b.span.start))
    });

    facts
}

#[derive(Clone, Copy)]
struct DeriveBuildCtx<'a> {
    rule: &'a DerivedRule,
    current_source: &'a str,
    facts_by_source: &'a BTreeMap<String, Vec<FactInstance>>,
    cache: &'a CrossFactCache,
}

#[derive(Clone, Copy)]
struct DerivePair<'a> {
    left: &'a FactInstance,
    right: Option<&'a FactInstance>,
    depth: Option<i64>,
}

struct DeriveEmitCtx<'a> {
    build: DeriveBuildCtx<'a>,
    filter_keys: &'a Option<Vec<(String, DeriveFieldRef)>>,
    filter_values: &'a mut BTreeMap<String, Value>,
}

fn emit_join_matches(
    ctx: &mut DeriveEmitCtx<'_>,
    left: &FactInstance,
    matches: Option<&Vec<&FactInstance>>,
    produced: &mut Vec<FactInstance>,
    errors: &mut Vec<EvalError>,
) {
    let Some(rights) = matches else {
        if ctx.build.rule.kind == DerivedJoinKind::Left {
            let pair = DerivePair {
                left,
                right: None,
                depth: None,
            };

            if let Some(instance) =
                build_derived_instance_filtered(ctx.build, pair, ctx.filter_keys, ctx.filter_values, errors)
            {
                produced.push(instance);
            }
        }

        return;
    };

    for right in rights {
        let pair = DerivePair {
            left,
            right: Some(right),
            depth: None,
        };

        if let Some(instance) =
            build_derived_instance_filtered(ctx.build, pair, ctx.filter_keys, ctx.filter_values, errors)
        {
            produced.push(instance);
        }
    }
}

fn build_filtered_right_index<'a>(
    right_all: &'a [FactInstance],
    right_fact: &str,
    right_keys: &[&str],
    needed_keys: &HashSet<&[String]>,
    rule: &DerivedRule,
    errors: &mut Vec<EvalError>,
) -> HashMap<Vec<String>, Vec<&'a FactInstance>> {
    if right_keys.len() == 1 && !META_FIELDS.contains(&right_keys[0]) {
        return build_single_field_right_index(right_all, right_fact, right_keys[0], needed_keys, rule, errors);
    }

    let mut right_index: HashMap<Vec<String>, Vec<&FactInstance>> = HashMap::new();

    for fact in right_all.iter().filter(|fact| fact.fact_name == right_fact) {
        if let Some(key) = extract_key_values(fact, right_keys, rule, errors)
            && needed_keys.contains(key.as_slice())
        {
            right_index.entry(key).or_default().push(fact);
        }
    }

    right_index
}

fn build_single_field_right_index<'a>(
    right_all: &'a [FactInstance],
    right_fact: &str,
    key_field: &str,
    needed_keys: &HashSet<&[String]>,
    rule: &DerivedRule,
    errors: &mut Vec<EvalError>,
) -> HashMap<Vec<String>, Vec<&'a FactInstance>> {
    let mut right_index: HashMap<Vec<String>, Vec<&FactInstance>> = HashMap::new();
    let needed_single: HashSet<&str> = needed_keys.iter().map(|key| key[0].as_str()).collect();

    for fact in right_all.iter().filter(|fact| fact.fact_name == right_fact) {
        index_single_field_fact(fact, key_field, &needed_single, rule, &mut right_index, errors);
    }

    right_index
}

fn index_single_field_fact<'a>(
    fact: &'a FactInstance,
    key_field: &str,
    needed_single: &HashSet<&str>,
    rule: &DerivedRule,
    right_index: &mut HashMap<Vec<String>, Vec<&'a FactInstance>>,
    errors: &mut Vec<EvalError>,
) {
    let Some(value) = fact.field(key_field) else {
        errors.push(EvalError::for_subject(
            fact.file_path.to_string(),
            fact.span,
            format!("{}.{}", rule.output_source, rule.output_fact),
            format!("missing join key field '{key_field}' on fact '{}'", fact.fact_name),
        ));

        return;
    };

    let key_str = match value {
        Value::Str(text) | Value::IntText(text) => text.as_str(),
        other => {
            let owned = value_to_key(other.clone());

            if needed_single.contains(owned.as_str()) {
                right_index.entry(vec![owned]).or_default().push(fact);
            }

            return;
        }
    };

    if needed_single.contains(key_str) {
        right_index.entry(vec![key_str.to_string()]).or_default().push(fact);
    }
}

fn evaluate_transitive_derive(
    rule: &DerivedRule,
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
    errors: &mut Vec<EvalError>,
) -> Vec<FactInstance> {
    let Some(all_facts) = facts_by_source.get(&rule.left_source) else {
        return Vec::new();
    };

    let edges = sorted_facts(all_facts, &rule.left_fact);
    let (incoming, edge_out_keys) = build_transitive_index(&edges, rule, errors);
    let mut produced = Vec::new();
    let cache = CrossFactCache::new();
    let filter_keys = derive_filter_keys(rule);
    let mut state = TransitiveBfsState {
        rule,
        edges: &edges,
        edge_out_keys: &edge_out_keys,
        incoming: &incoming,
        facts_by_source,
        cache: &cache,
        filter_keys: &filter_keys,
        filter_values: BTreeMap::new(),
        visited: HashSet::new(),
        queue: VecDeque::new(),
    };

    // Run cycle-safe BFS per starting edge, deduplicating reached target keys so cycles terminate
    // and diamond graphs emit one shortest-depth path per (start edge, reached target key).
    for start_idx in 0..edges.len() {
        state.expand_from(start_idx, &mut produced, errors);
    }

    produced
}

type TransitiveIndex = (HashMap<Vec<String>, Vec<usize>>, Vec<Option<Vec<String>>>);

fn build_transitive_index(edges: &[&FactInstance], rule: &DerivedRule, errors: &mut Vec<EvalError>) -> TransitiveIndex {
    let out_keys: Vec<&str> = rule.on.iter().map(|pair| pair.left.as_str()).collect();
    let in_keys: Vec<&str> = rule.on.iter().map(|pair| pair.right.as_str()).collect();
    let mut incoming: HashMap<Vec<String>, Vec<usize>> = HashMap::new();
    let mut edge_out_keys = Vec::with_capacity(edges.len());

    for (idx, edge) in edges.iter().enumerate() {
        if let Some(in_key) = extract_key_values(edge, &in_keys, rule, errors) {
            incoming.entry(in_key).or_default().push(idx);
        }

        edge_out_keys.push(extract_key_values(edge, &out_keys, rule, errors));
    }

    (incoming, edge_out_keys)
}

struct TransitiveBfsState<'a> {
    rule: &'a DerivedRule,
    edges: &'a [&'a FactInstance],
    edge_out_keys: &'a [Option<Vec<String>>],
    incoming: &'a HashMap<Vec<String>, Vec<usize>>,
    facts_by_source: &'a BTreeMap<String, Vec<FactInstance>>,
    cache: &'a CrossFactCache,
    filter_keys: &'a Option<Vec<(String, DeriveFieldRef)>>,
    filter_values: BTreeMap<String, Value>,
    visited: HashSet<&'a Vec<String>>,
    queue: VecDeque<(usize, i64)>,
}

impl<'a> TransitiveBfsState<'a> {
    fn expand_from(&mut self, start_idx: usize, produced: &mut Vec<FactInstance>, errors: &mut Vec<EvalError>) {
        let Some(start_target) = &self.edge_out_keys[start_idx] else {
            return;
        };

        let start_edge = self.edges[start_idx];

        self.visited.clear();
        self.visited.insert(start_target);
        self.queue.clear();
        self.queue.push_back((start_idx, 1));

        while let Some((curr_idx, depth)) = self.queue.pop_front() {
            let build = DeriveBuildCtx {
                rule: self.rule,
                current_source: &self.rule.left_source,
                facts_by_source: self.facts_by_source,
                cache: self.cache,
            };

            let pair = DerivePair {
                left: start_edge,
                right: Some(self.edges[curr_idx]),
                depth: Some(depth),
            };

            if let Some(instance) =
                build_derived_instance_filtered(build, pair, self.filter_keys, &mut self.filter_values, errors)
            {
                produced.push(instance);
            }

            if self.rule.max_depth.is_some_and(|limit| depth >= i64::from(limit)) {
                continue;
            }

            self.enqueue_neighbors(curr_idx, depth);
        }
    }

    fn enqueue_neighbors(&mut self, curr_idx: usize, depth: i64) {
        let Some(curr_target) = &self.edge_out_keys[curr_idx] else {
            return;
        };

        let Some(next_indices) = self.incoming.get(curr_target) else {
            return;
        };

        for &next_idx in next_indices {
            if let Some(next_target) = &self.edge_out_keys[next_idx]
                && self.visited.insert(next_target)
            {
                self.queue.push_back((next_idx, depth + 1));
            }
        }
    }
}

/// Moves inputs of a pure `union` derive out of `facts_by_source` without cloning any facts.
pub(super) fn evaluate_union_derive_moving(
    rule: &DerivedRule,
    facts_by_source: &mut BTreeMap<String, Vec<FactInstance>>,
) -> Vec<FactInstance> {
    let inputs: Vec<(&str, &str)> = std::iter::once((rule.left_source.as_str(), rule.left_fact.as_str()))
        .chain(rule.unions.iter().map(|(src, fact)| (src.as_str(), fact.as_str())))
        .collect();

    // Collect source names once so we can remove and partition each Vec in place without borrowing conflicts.
    let mut source_order: Vec<String> = Vec::new();

    for &(src, _) in &inputs {
        if !source_order.iter().any(|existing| existing == src) {
            source_order.push(src.to_string());
        }
    }

    let mut tagged: Vec<(usize, FactInstance)> = Vec::new();

    for source_name in source_order {
        partition_union_source(&source_name, &inputs, &rule.output_fact, facts_by_source, &mut tagged);
    }

    tagged.sort_unstable_by(|(idx_a, a), (idx_b, b)| {
        a.file_path
            .cmp(&b.file_path)
            .then_with(|| a.span.start.cmp(&b.span.start))
            .then_with(|| a.span.end.cmp(&b.span.end))
            .then_with(|| inputs[*idx_a].0.cmp(inputs[*idx_b].0))
            .then_with(|| inputs[*idx_a].1.cmp(inputs[*idx_b].1))
    });

    tagged.into_iter().map(|(_, fact)| fact).collect()
}

fn partition_union_source(
    source_name: &str,
    inputs: &[(&str, &str)],
    output_fact: &str,
    facts_by_source: &mut BTreeMap<String, Vec<FactInstance>>,
    tagged: &mut Vec<(usize, FactInstance)>,
) {
    let Some(mut all_facts) = facts_by_source.remove(source_name) else {
        return;
    };

    let mut kept = Vec::with_capacity(all_facts.len());

    for mut fact in all_facts.drain(..) {
        let Some(input_idx) = inputs
            .iter()
            .position(|&(src, name)| src == source_name && name == fact.fact_name)
        else {
            kept.push(fact);

            continue;
        };

        fact.fact_name.clear();
        fact.fact_name.push_str(output_fact);
        tagged.push((input_idx, fact));
    }

    if !kept.is_empty() {
        facts_by_source.insert(source_name.to_string(), kept);
    }
}

fn evaluate_union_derive(
    rule: &DerivedRule,
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
    errors: &mut Vec<EvalError>,
) -> Vec<FactInstance> {
    let entries = collect_sorted_union_entries(rule, facts_by_source);

    if rule.filter.is_none() && rule.computed.is_empty() {
        return entries
            .into_iter()
            .map(|(_, fact)| clone_union_fact(&rule.output_fact, fact))
            .collect();
    }

    let mut produced = Vec::with_capacity(entries.len());
    let cache = CrossFactCache::new();

    for (source_name, fact) in entries {
        let fields = fact.fields_map();
        let build = DeriveBuildCtx {
            rule,
            current_source: source_name,
            facts_by_source,
            cache: &cache,
        };

        if let Some(instance) = finalize_derived_instance(build, fact, fields, false, errors) {
            produced.push(instance);
        }
    }

    produced
}

fn collect_sorted_union_entries<'a>(
    rule: &'a DerivedRule,
    facts_by_source: &'a BTreeMap<String, Vec<FactInstance>>,
) -> Vec<(&'a str, &'a FactInstance)> {
    let inputs =
        std::iter::once((&rule.left_source, &rule.left_fact)).chain(rule.unions.iter().map(|(src, fact)| (src, fact)));
    let mut entries = Vec::new();

    for (source_name, fact_name) in inputs {
        let Some(all_facts) = facts_by_source.get(source_name.as_str()) else {
            continue;
        };

        for fact in all_facts.iter().filter(|fact| fact.fact_name == *fact_name) {
            entries.push((source_name.as_str(), fact));
        }
    }

    entries.sort_unstable_by(|(src_a, a), (src_b, b)| {
        a.file_path
            .cmp(&b.file_path)
            .then_with(|| a.span.start.cmp(&b.span.start))
            .then_with(|| a.span.end.cmp(&b.span.end))
            .then_with(|| src_a.cmp(src_b))
            .then_with(|| a.fact_name.cmp(&b.fact_name))
    });

    entries
}

fn clone_union_fact(output_fact: &str, fact: &FactInstance) -> FactInstance {
    FactInstance {
        fact_name: output_fact.to_string(),
        source_id: fact.source_id,
        file_path: fact.file_path.clone(),
        file_dir: fact.file_dir.clone(),
        file_name: fact.file_name.clone(),
        file_ext: fact.file_ext.clone(),
        line: fact.line,
        end_line: fact.end_line,
        span: fact.span,
        fields: fact.fields.clone(),
    }
}

enum DeriveFieldRef {
    Depth,
    Matched,
    Right(String),
    Left(String),
}

fn derive_filter_keys(rule: &DerivedRule) -> Option<Vec<(String, DeriveFieldRef)>> {
    let filter = rule.filter.as_ref()?;
    let mut refs = BTreeSet::new();

    if !filter.collect_referenced_captures(&mut refs) {
        return None;
    }

    let alias_prefix = format!("{}.", rule.alias);
    let keys = refs
        .into_iter()
        .map(|name| {
            let source_ref = classify_derive_field_ref(rule, &alias_prefix, &name);
            (name, source_ref)
        })
        .collect();

    Some(keys)
}

fn classify_derive_field_ref(rule: &DerivedRule, alias_prefix: &str, name: &str) -> DeriveFieldRef {
    if rule.kind == DerivedJoinKind::Transitive && name == "depth" {
        return DeriveFieldRef::Depth;
    }

    let Some(field) = name.strip_prefix(alias_prefix) else {
        return DeriveFieldRef::Left(name.to_string());
    };

    if rule.kind != DerivedJoinKind::Transitive && field == "matched" {
        return DeriveFieldRef::Matched;
    }

    DeriveFieldRef::Right(field.to_string())
}

fn build_derived_instance_filtered(
    build: DeriveBuildCtx<'_>,
    pair: DerivePair<'_>,
    filter_keys: &Option<Vec<(String, DeriveFieldRef)>>,
    filter_values: &mut BTreeMap<String, Value>,
    errors: &mut Vec<EvalError>,
) -> Option<FactInstance> {
    if let (Some(filter), Some(keys)) = (&build.rule.filter, filter_keys) {
        populate_derive_filter_values(build.rule, pair.left, pair.right, pair.depth, keys, filter_values);

        if !eval_fast_derive_filter(
            build.rule,
            pair.left,
            filter,
            build.facts_by_source,
            build.cache,
            filter_values,
            errors,
        ) {
            return None;
        }

        return materialize_derived_instance(build, pair, true, errors);
    }

    materialize_derived_instance(build, pair, false, errors)
}

fn populate_derive_filter_values(
    rule: &DerivedRule,
    left: &FactInstance,
    right: Option<&FactInstance>,
    depth: Option<i64>,
    keys: &[(String, DeriveFieldRef)],
    filter_values: &mut BTreeMap<String, Value>,
) {
    filter_values.clear();

    for (name, field_ref) in keys {
        if let Some(val) = resolve_derive_field_ref(rule, left, right, depth, field_ref) {
            filter_values.insert(name.clone(), val);
        }
    }
}

fn resolve_derive_field_ref(
    rule: &DerivedRule,
    left: &FactInstance,
    right: Option<&FactInstance>,
    depth: Option<i64>,
    field_ref: &DeriveFieldRef,
) -> Option<Value> {
    match field_ref {
        DeriveFieldRef::Depth => depth.map(Value::Int),
        DeriveFieldRef::Matched => Some(Value::Bool(right.is_some())),
        DeriveFieldRef::Left(field) => left.get(field),
        DeriveFieldRef::Right(field) => match right {
            Some(rhs) => rhs.get(field),
            None if rule.right_fields.iter().any(|known| known == field) => Some(default_unmatched_value(field)),
            None => None,
        },
    }
}

fn eval_fast_derive_filter(
    rule: &DerivedRule,
    left: &FactInstance,
    filter: &WhereExpr,
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
    cache: &CrossFactCache,
    filter_values: &BTreeMap<String, Value>,
    errors: &mut Vec<EvalError>,
) -> bool {
    let empty_caps = BTreeMap::new();
    let ctx = EvalCtx {
        captures: &empty_caps,
        values: Some(filter_values),
        source: "",
        ignore: IgnoreRules::default(),
        patterns: &[],
        cross_facts: Some(CrossFactCtx {
            facts_by_source,
            current_source: &rule.left_source,
            current_fact: left,
            cache,
        }),
    };

    filter.try_matches_with(ctx).unwrap_or_else(|message| {
        errors.push(EvalError::for_subject(
            left.file_path.to_string(),
            left.span,
            format!("{}.{}", rule.output_source, rule.output_fact),
            message,
        ));

        false
    })
}

fn default_unmatched_value(name: &str) -> Value {
    if matches!(name, "line" | "end_line" | "start" | "end") {
        Value::Int(0)
    } else {
        Value::Str(String::new())
    }
}

fn materialize_derived_instance(
    build: DeriveBuildCtx<'_>,
    pair: DerivePair<'_>,
    filter_passed: bool,
    errors: &mut Vec<EvalError>,
) -> Option<FactInstance> {
    let mut fields = pair.left.fields_map();

    if let Some(hops) = pair.depth {
        fields.insert("depth".to_string(), Value::Int(hops));
    } else {
        fields.insert(
            format!("{}.matched", build.rule.alias),
            Value::Bool(pair.right.is_some()),
        );
    }
    insert_right_fields(build.rule, pair.right, &mut fields);

    finalize_derived_instance(build, pair.left, fields, filter_passed, errors)
}

fn insert_right_fields(rule: &DerivedRule, right: Option<&FactInstance>, fields: &mut BTreeMap<String, Value>) {
    let Some(rhs) = right else {
        for name in &rule.right_fields {
            fields.insert(format!("{}.{name}", rule.alias), default_unmatched_value(name));
        }

        return;
    };

    for meta in META_FIELDS {
        if let Some(val) = rhs.get(meta) {
            fields.insert(format!("{}.{meta}", rule.alias), val);
        }
    }

    for (name, val) in &rhs.fields {
        fields.insert(format!("{}.{name}", rule.alias), val.clone());
    }
}

fn finalize_derived_instance(
    build: DeriveBuildCtx<'_>,
    left: &FactInstance,
    mut fields: BTreeMap<String, Value>,
    filter_passed: bool,
    errors: &mut Vec<EvalError>,
) -> Option<FactInstance> {
    let need_filter = !filter_passed && build.rule.filter.is_some();

    if !need_filter && build.rule.computed.is_empty() {
        return Some(build_fact_instance(&build.rule.output_fact, left, fields));
    }

    let mut eval_values = with_left_meta_fields(&fields, left);
    let empty_caps = BTreeMap::new();
    let env = DerivedEvalEnv {
        rule: build.rule,
        current_source: build.current_source,
        left,
        facts_by_source: build.facts_by_source,
        cache: build.cache,
        empty_caps: &empty_caps,
    };

    if need_filter
        && let Some(filter) = &build.rule.filter
        && !env.eval_filter(filter, &eval_values, errors)
    {
        return None;
    }

    for computed in &build.rule.computed {
        let val = env.eval_computed(&computed.expr, &eval_values, errors)?;

        eval_values.insert(computed.name.clone(), val.clone());
        fields.insert(computed.name.clone(), val);
    }

    Some(build_fact_instance(&build.rule.output_fact, left, fields))
}

struct DerivedEvalEnv<'a> {
    rule: &'a DerivedRule,
    current_source: &'a str,
    left: &'a FactInstance,
    facts_by_source: &'a BTreeMap<String, Vec<FactInstance>>,
    cache: &'a CrossFactCache,
    empty_caps: &'a BTreeMap<String, crate::Span>,
}

impl<'a> DerivedEvalEnv<'a> {
    fn ctx(&self, eval_values: &'a BTreeMap<String, Value>) -> EvalCtx<'a> {
        EvalCtx {
            captures: self.empty_caps,
            values: Some(eval_values),
            source: "",
            ignore: IgnoreRules::default(),
            patterns: &[],
            cross_facts: Some(CrossFactCtx {
                facts_by_source: self.facts_by_source,
                current_source: self.current_source,
                current_fact: self.left,
                cache: self.cache,
            }),
        }
    }

    fn eval_filter(
        &self,
        filter: &WhereExpr,
        eval_values: &BTreeMap<String, Value>,
        errors: &mut Vec<EvalError>,
    ) -> bool {
        filter
            .try_matches_with(self.ctx(eval_values))
            .unwrap_or_else(|message| {
                self.push_error(message, errors);

                false
            })
    }

    fn eval_computed(
        &self,
        expr: &WhereExpr,
        eval_values: &BTreeMap<String, Value>,
        errors: &mut Vec<EvalError>,
    ) -> Option<Value> {
        match expr.eval_with(self.ctx(eval_values)) {
            Ok(val) => Some(val),
            Err(message) => {
                self.push_error(message, errors);

                None
            }
        }
    }

    fn push_error(&self, message: String, errors: &mut Vec<EvalError>) {
        errors.push(EvalError::for_subject(
            self.left.file_path.to_string(),
            self.left.span,
            format!("{}.{}", self.rule.output_source, self.rule.output_fact),
            message,
        ));
    }
}

fn with_left_meta_fields(fields: &BTreeMap<String, Value>, left: &FactInstance) -> BTreeMap<String, Value> {
    let mut eval_values = fields.clone();

    for meta in META_FIELDS {
        if let Some(val) = left.get(meta) {
            eval_values.insert(meta.to_string(), val);
        }
    }

    eval_values
}

fn build_fact_instance(output_fact: &str, left: &FactInstance, fields: BTreeMap<String, Value>) -> FactInstance {
    FactInstance {
        fact_name: output_fact.to_string(),
        source_id: left.source_id,
        file_path: left.file_path.clone(),
        file_dir: left.file_dir.clone(),
        file_name: left.file_name.clone(),
        file_ext: left.file_ext.clone(),
        line: left.line,
        end_line: left.end_line,
        span: left.span,
        fields: fields.into_iter().collect(),
    }
}

fn extract_key_values(
    fact: &FactInstance,
    fields: &[&str],
    rule: &DerivedRule,
    errors: &mut Vec<EvalError>,
) -> Option<Vec<String>> {
    let mut key = Vec::with_capacity(fields.len());

    for &field in fields {
        let Some(val) = fact.get(field) else {
            errors.push(EvalError::for_subject(
                fact.file_path.to_string(),
                fact.span,
                format!("{}.{}", rule.output_source, rule.output_fact),
                format!("missing join key field '{field}' on fact '{}'", fact.fact_name),
            ));

            continue;
        };

        key.push(value_to_key(val));
    }

    (key.len() == fields.len()).then_some(key)
}
