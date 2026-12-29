// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Evaluates top-level `derive` joins (inner and left outer) and cross-source `for each` query rules.
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use super::cross_fact_cache::CrossFactCache;
use super::join::META_FIELDS;
use super::{EvalError, FactInstance};
use crate::{
    CrossFactCtx, DerivedJoinKind, DerivedRule, Diagnostic, EvalCtx, IgnoreRules, QueryRule, Value, WhereExpr,
};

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

    let mut left_facts: Vec<&FactInstance> = left_all
        .iter()
        .filter(|fact| fact.fact_name == rule.left_fact)
        .collect();
    left_facts.sort_by(|a, b| {
        a.file_path
            .cmp(&b.file_path)
            .then_with(|| a.span.start.cmp(&b.span.start))
    });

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
        rule,
        facts_by_source,
        cache: &cache,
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

struct DeriveEmitCtx<'a> {
    rule: &'a DerivedRule,
    facts_by_source: &'a BTreeMap<String, Vec<FactInstance>>,
    cache: &'a CrossFactCache,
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
        if ctx.rule.kind == DerivedJoinKind::Left
            && let Some(instance) = build_derived_instance_filtered(
                ctx.rule,
                left,
                None,
                None,
                ctx.facts_by_source,
                ctx.cache,
                ctx.filter_keys,
                ctx.filter_values,
                errors,
            )
        {
            produced.push(instance);
        }
        return;
    };

    for right in rights {
        if let Some(instance) = build_derived_instance_filtered(
            ctx.rule,
            left,
            Some(right),
            None,
            ctx.facts_by_source,
            ctx.cache,
            ctx.filter_keys,
            ctx.filter_values,
            errors,
        ) {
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
    let mut right_index: HashMap<Vec<String>, Vec<&FactInstance>> = HashMap::new();
    if right_keys.len() == 1 && !META_FIELDS.contains(&right_keys[0]) {
        let key_field = right_keys[0];
        let needed_single: HashSet<&str> = needed_keys.iter().map(|key| key[0].as_str()).collect();
        for fact in right_all.iter().filter(|fact| fact.fact_name == right_fact) {
            match fact.field(key_field) {
                Some(Value::Str(text) | Value::IntText(text)) => {
                    if needed_single.contains(text.as_str()) {
                        right_index.entry(vec![text.clone()]).or_default().push(fact);
                    }
                }
                Some(value) => {
                    let key_str = value_to_key(value.clone());
                    if needed_single.contains(key_str.as_str()) {
                        right_index.entry(vec![key_str]).or_default().push(fact);
                    }
                }
                None => {
                    errors.push(EvalError::for_subject(
                        fact.file_path.to_string(),
                        fact.span,
                        format!("{}.{}", rule.output_source, rule.output_fact),
                        format!("missing join key field '{key_field}' on fact '{}'", fact.fact_name),
                    ));
                }
            }
        }

        return right_index;
    }

    for fact in right_all.iter().filter(|fact| fact.fact_name == right_fact) {
        if let Some(key) = extract_key_values(fact, right_keys, rule, errors)
            && needed_keys.contains(key.as_slice())
        {
            right_index.entry(key).or_default().push(fact);
        }
    }

    right_index
}

fn evaluate_transitive_derive(
    rule: &DerivedRule,
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
    errors: &mut Vec<EvalError>,
) -> Vec<FactInstance> {
    let Some(all_facts) = facts_by_source.get(&rule.left_source) else {
        return Vec::new();
    };

    let mut edges: Vec<&FactInstance> = all_facts
        .iter()
        .filter(|fact| fact.fact_name == rule.left_fact)
        .collect();
    edges.sort_by(|a, b| {
        a.file_path
            .cmp(&b.file_path)
            .then_with(|| a.span.start.cmp(&b.span.start))
    });

    let out_keys: Vec<&str> = rule.on.iter().map(|pair| pair.left.as_str()).collect();
    let in_keys: Vec<&str> = rule.on.iter().map(|pair| pair.right.as_str()).collect();
    let mut incoming: HashMap<Vec<String>, Vec<usize>> = HashMap::new();
    let mut edge_out_keys: Vec<Option<Vec<String>>> = Vec::with_capacity(edges.len());

    for (idx, edge) in edges.iter().enumerate() {
        if let Some(in_key) = extract_key_values(edge, &in_keys, rule, errors) {
            incoming.entry(in_key).or_default().push(idx);
        }
        edge_out_keys.push(extract_key_values(edge, &out_keys, rule, errors));
    }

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
            if let Some(instance) = build_derived_instance_filtered(
                self.rule,
                start_edge,
                Some(self.edges[curr_idx]),
                Some(depth),
                self.facts_by_source,
                self.cache,
                self.filter_keys,
                &mut self.filter_values,
                errors,
            ) {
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
        let Some(mut all_facts) = facts_by_source.remove(&source_name) else {
            continue;
        };
        let mut kept = Vec::with_capacity(all_facts.len());
        for mut fact in all_facts.drain(..) {
            if let Some(input_idx) = inputs
                .iter()
                .position(|&(src, name)| src == source_name && name == fact.fact_name)
            {
                fact.fact_name.clear();
                fact.fact_name.push_str(&rule.output_fact);
                tagged.push((input_idx, fact));
            } else {
                kept.push(fact);
            }
        }
        if !kept.is_empty() {
            facts_by_source.insert(source_name, kept);
        }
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

fn evaluate_union_derive(
    rule: &DerivedRule,
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
    errors: &mut Vec<EvalError>,
) -> Vec<FactInstance> {
    let inputs =
        std::iter::once((&rule.left_source, &rule.left_fact)).chain(rule.unions.iter().map(|(src, fact)| (src, fact)));

    let mut entries: Vec<(&str, &FactInstance)> = Vec::new();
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

    let mut produced = Vec::with_capacity(entries.len());
    if rule.filter.is_none() && rule.computed.is_empty() {
        for (_, fact) in entries {
            produced.push(FactInstance {
                fact_name: rule.output_fact.clone(),
                source_id: fact.source_id,
                file_path: fact.file_path.clone(),
                file_dir: fact.file_dir.clone(),
                file_name: fact.file_name.clone(),
                file_ext: fact.file_ext.clone(),
                line: fact.line,
                end_line: fact.end_line,
                span: fact.span,
                fields: fact.fields.clone(),
            });
        }

        return produced;
    }

    let cache = CrossFactCache::new();

    for (source_name, fact) in entries {
        let fields = fact.fields_map();
        if let Some(instance) =
            finalize_derived_instance(rule, source_name, fact, fields, facts_by_source, &cache, false, errors)
        {
            produced.push(instance);
        }
    }

    produced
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
    let mut keys = Vec::with_capacity(refs.len());

    for name in refs {
        let source_ref = if rule.kind == DerivedJoinKind::Transitive && name == "depth" {
            DeriveFieldRef::Depth
        } else if let Some(field) = name.strip_prefix(&alias_prefix) {
            if rule.kind != DerivedJoinKind::Transitive && field == "matched" {
                DeriveFieldRef::Matched
            } else {
                DeriveFieldRef::Right(field.to_string())
            }
        } else {
            DeriveFieldRef::Left(name.clone())
        };
        keys.push((name, source_ref));
    }

    Some(keys)
}

#[allow(clippy::too_many_arguments)]
fn build_derived_instance_filtered(
    rule: &DerivedRule,
    left: &FactInstance,
    right: Option<&FactInstance>,
    depth: Option<i64>,
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
    cache: &CrossFactCache,
    filter_keys: &Option<Vec<(String, DeriveFieldRef)>>,
    filter_values: &mut BTreeMap<String, Value>,
    errors: &mut Vec<EvalError>,
) -> Option<FactInstance> {
    if let (Some(filter), Some(keys)) = (&rule.filter, filter_keys) {
        filter_values.clear();
        for (name, field_ref) in keys {
            let value = match field_ref {
                DeriveFieldRef::Depth => depth.map(Value::Int),
                DeriveFieldRef::Matched => Some(Value::Bool(right.is_some())),
                DeriveFieldRef::Right(field) => match right {
                    Some(rhs) => rhs.get(field),
                    None if rule.right_fields.iter().any(|known| known == field) => {
                        Some(default_unmatched_value(field))
                    }
                    None => None,
                },
                DeriveFieldRef::Left(field) => left.get(field),
            };
            if let Some(val) = value {
                filter_values.insert(name.clone(), val);
            }
        }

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
        match filter.try_matches_with(ctx) {
            Ok(true) => {}
            Ok(false) => return None,
            Err(message) => {
                errors.push(EvalError::for_subject(
                    left.file_path.to_string(),
                    left.span,
                    format!("{}.{}", rule.output_source, rule.output_fact),
                    message,
                ));
                return None;
            }
        }

        return materialize_derived_instance(rule, left, right, depth, facts_by_source, cache, true, errors);
    }

    materialize_derived_instance(rule, left, right, depth, facts_by_source, cache, false, errors)
}

fn default_unmatched_value(name: &str) -> Value {
    if matches!(name, "line" | "end_line" | "start" | "end") {
        Value::Int(0)
    } else {
        Value::Str(String::new())
    }
}

#[allow(clippy::too_many_arguments)]
fn materialize_derived_instance(
    rule: &DerivedRule,
    left: &FactInstance,
    right: Option<&FactInstance>,
    depth: Option<i64>,
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
    cache: &CrossFactCache,
    filter_passed: bool,
    errors: &mut Vec<EvalError>,
) -> Option<FactInstance> {
    let mut fields = left.fields_map();
    if let Some(hops) = depth {
        fields.insert("depth".to_string(), Value::Int(hops));
    } else {
        fields.insert(format!("{}.matched", rule.alias), Value::Bool(right.is_some()));
    }

    if let Some(rhs) = right {
        for meta in META_FIELDS {
            if let Some(val) = rhs.get(meta) {
                fields.insert(format!("{}.{meta}", rule.alias), val);
            }
        }
        for (name, val) in &rhs.fields {
            fields.insert(format!("{}.{name}", rule.alias), val.clone());
        }
    } else {
        for name in &rule.right_fields {
            fields.insert(format!("{}.{name}", rule.alias), default_unmatched_value(name));
        }
    }

    finalize_derived_instance(
        rule,
        &rule.left_source,
        left,
        fields,
        facts_by_source,
        cache,
        filter_passed,
        errors,
    )
}

#[allow(clippy::too_many_arguments)]
fn finalize_derived_instance(
    rule: &DerivedRule,
    current_source: &str,
    left: &FactInstance,
    mut fields: BTreeMap<String, Value>,
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
    cache: &CrossFactCache,
    filter_passed: bool,
    errors: &mut Vec<EvalError>,
) -> Option<FactInstance> {
    let need_filter = !filter_passed && rule.filter.is_some();
    if !need_filter && rule.computed.is_empty() {
        return Some(build_fact_instance(&rule.output_fact, left, fields));
    }

    let mut eval_values = with_left_meta_fields(&fields, left);
    let empty_caps = BTreeMap::new();
    let env = DerivedEvalEnv {
        rule,
        current_source,
        left,
        facts_by_source,
        cache,
        empty_caps: &empty_caps,
    };

    if need_filter
        && let Some(filter) = &rule.filter
        && !env.eval_filter(filter, &eval_values, errors)
    {
        return None;
    }

    for computed in &rule.computed {
        let val = env.eval_computed(&computed.expr, &eval_values, errors)?;
        eval_values.insert(computed.name.clone(), val.clone());
        fields.insert(computed.name.clone(), val);
    }

    Some(build_fact_instance(&rule.output_fact, left, fields))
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
        match filter.try_matches_with(self.ctx(eval_values)) {
            Ok(passed) => passed,
            Err(message) => {
                self.push_error(message, errors);
                false
            }
        }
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

fn value_to_key(val: Value) -> String {
    match val {
        Value::Str(text) | Value::IntText(text) => text,
        Value::Int(num) => num.to_string(),
        Value::Bool(flag) => flag.to_string(),
    }
}

/// Evaluates top-level `for each <var> in <Source>.<Fact>` rules over extracted and derived facts.
pub fn evaluate_queries(
    query_rules: &[QueryRule],
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
) -> Result<Vec<Diagnostic>, Vec<EvalError>> {
    let mut diagnostics = Vec::new();
    let mut errors = Vec::new();
    let empty_caps = BTreeMap::new();
    let cache = CrossFactCache::new();
    let env = QueryEvalEnv {
        facts_by_source,
        cache: &cache,
        empty_caps: &empty_caps,
    };

    for rule in query_rules {
        evaluate_single_query(rule, &env, &mut diagnostics, &mut errors);
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(diagnostics)
}

struct QueryEvalEnv<'a> {
    facts_by_source: &'a BTreeMap<String, Vec<FactInstance>>,
    cache: &'a CrossFactCache,
    empty_caps: &'a BTreeMap<String, crate::Span>,
}

fn evaluate_single_query(
    rule: &QueryRule,
    env: &QueryEvalEnv<'_>,
    diagnostics: &mut Vec<Diagnostic>,
    errors: &mut Vec<EvalError>,
) {
    let Some(all_facts) = env.facts_by_source.get(&rule.source) else {
        return;
    };

    let mut facts: Vec<&FactInstance> = all_facts.iter().filter(|fact| fact.fact_name == rule.fact).collect();
    facts.sort_by(|a, b| {
        a.file_path
            .cmp(&b.file_path)
            .then_with(|| a.span.start.cmp(&b.span.start))
    });

    let filter_keys = rule
        .filter
        .as_ref()
        .and_then(|filter| query_filter_keys(&rule.var, filter));
    let mut filter_values = BTreeMap::new();
    let mut full_values = BTreeMap::new();

    for fact in facts {
        if let Some(filter) = &rule.filter {
            let values = select_query_filter_values(
                &rule.var,
                fact,
                filter_keys.as_deref(),
                &mut filter_values,
                &mut full_values,
            );
            if !query_filter_matches(rule, fact, filter, values, env, errors) {
                continue;
            }
        }

        if rule.filter.is_none() || filter_keys.is_some() {
            populate_query_values(&rule.var, fact, &mut full_values);
        }

        diagnostics.push(Diagnostic {
            rule_id: rule.id,
            severity: rule.severity,
            location: Some(crate::DiagnosticLocation {
                source: fact.source_id,
                span: fact.span,
            }),
            message: rule.message.render_values(&full_values),
            why: rule.why.as_ref().map(|tpl| tpl.render_values(&full_values)),
        });
    }
}

fn select_query_filter_values<'a>(
    var: &str,
    fact: &FactInstance,
    filter_keys: Option<&[(String, String)]>,
    filter_values: &'a mut BTreeMap<String, Value>,
    full_values: &'a mut BTreeMap<String, Value>,
) -> &'a BTreeMap<String, Value> {
    let Some(keys) = filter_keys else {
        populate_query_values(var, fact, full_values);
        return full_values;
    };

    filter_values.clear();
    for (prefixed, field) in keys {
        if let Some(val) = fact.get(field) {
            filter_values.insert(prefixed.clone(), val);
        }
    }

    filter_values
}

fn query_filter_matches(
    rule: &QueryRule,
    fact: &FactInstance,
    filter: &WhereExpr,
    values: &BTreeMap<String, Value>,
    env: &QueryEvalEnv<'_>,
    errors: &mut Vec<EvalError>,
) -> bool {
    let ctx = EvalCtx {
        captures: env.empty_caps,
        values: Some(values),
        source: "",
        ignore: IgnoreRules::default(),
        patterns: &[],
        cross_facts: Some(CrossFactCtx {
            facts_by_source: env.facts_by_source,
            current_source: &rule.source,
            current_fact: fact,
            cache: env.cache,
        }),
    };

    match filter.try_matches_with(ctx) {
        Ok(passed) => passed,
        Err(message) => {
            errors.push(EvalError::for_rule(
                fact.file_path.to_string(),
                fact.span,
                rule.id,
                message,
            ));
            false
        }
    }
}

fn query_filter_keys(var: &str, filter: &WhereExpr) -> Option<Vec<(String, String)>> {
    let mut refs = BTreeSet::new();
    if !filter.collect_referenced_captures(&mut refs) {
        return None;
    }

    let prefix = format!("{var}.");
    let mut keys = Vec::with_capacity(refs.len());
    for name in refs {
        let field = name.strip_prefix(&prefix)?;
        keys.push((name.clone(), field.to_string()));
    }

    Some(keys)
}

fn populate_query_values(var: &str, fact: &FactInstance, values: &mut BTreeMap<String, Value>) {
    values.clear();

    for meta in META_FIELDS {
        if let Some(val) = fact.get(meta) {
            values.insert(format!("{var}.{meta}"), val);
        }
    }

    for (name, val) in &fact.fields {
        values.insert(format!("{var}.{name}"), val.clone());
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{evaluate_derives, evaluate_queries};
    use crate::{
        Interner, SourceTable, evaluate_groups, evaluate_joins, extract_facts, lower_derived_rules,
        lower_group_rules_with_derived, lower_join_rules_with_derived, lower_query_rules, lower_source,
        parse_definition_file,
    };

    fn run_pipeline(definition: &str, files_by_source: &[(&str, &[(&str, &str)])]) -> Vec<crate::Diagnostic> {
        let parsed = parse_definition_file(definition).unwrap();
        let mut interner = Interner::new();
        let mut plans = Vec::new();
        let mut sources = SourceTable::new();
        let mut facts_by_source = BTreeMap::new();

        for source_ast in parsed.all_sources() {
            let plan = lower_source(source_ast, &mut interner).unwrap();
            let mut extracted = Vec::new();

            if let Some((_, files)) = files_by_source.iter().find(|(name, _)| *name == source_ast.name) {
                for &(path, text) in *files {
                    let id = sources.add(path, text);
                    extracted.extend(extract_facts(&plan, sources.get(id)).unwrap());
                }
            }

            facts_by_source.insert(source_ast.name.clone(), extracted);
            plans.push(plan);
        }

        let derives = lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
        let joins = lower_join_rules_with_derived(&parsed.join_rules, &plans, &derives, &mut interner).unwrap();
        let groups = lower_group_rules_with_derived(&parsed.group_rules, &plans, &derives, &mut interner).unwrap();
        let queries = lower_query_rules(&parsed.query_rules, &plans, &derives, &mut interner).unwrap();

        evaluate_derives(&derives, &mut facts_by_source).unwrap();

        let mut diagnostics = Vec::new();
        diagnostics.extend(evaluate_joins(&joins, &facts_by_source).unwrap());
        diagnostics.extend(evaluate_groups(&groups, &facts_by_source).unwrap());
        diagnostics.extend(evaluate_queries(&queries, &facts_by_source).unwrap());
        diagnostics
    }

    #[test]
    fn evaluate_derives_inner_join_emits_one_row_per_match() {
        // Arrange.
        let def = r#"
source App from "**/*.app" {
  fact Route match "route" path:ident handler:ident
  fact Tag match "tag" handler:ident tag:ident
}

derive Flow.TaggedRoute from App.Route
  join App.Tag as t on (handler)

info TAGGED
  for each r in Flow.TaggedRoute
  message "{r.path}:{r.t.tag}"
"#;
        let files = [(
            "App",
            [("a.app", "route users GetUsers\ntag GetUsers auth\ntag GetUsers audit")].as_slice(),
        )];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["users:auth", "users:audit"]);
    }

    #[test]
    fn evaluate_derives_left_join_keeps_unmatched_left_rows() {
        // Arrange.
        let def = r#"
source Api from "**/*.api" {
  fact Endpoint match "endpoint" path:ident
}

source Docs from "**/*.doc" {
  fact Doc match "doc" path:ident owner:ident
}

derive Flow.EndpointDoc from Api.Endpoint
  left join Docs.Doc as d on (path)

warn UNDOCUMENTED
  for each r in Flow.EndpointDoc
  where !r.d.matched
  message "{r.path}"
"#;
        let files = [
            ("Api", [("a.api", "endpoint health\nendpoint admin")].as_slice()),
            ("Docs", [("a.doc", "doc health platform")].as_slice()),
        ];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["admin"]);
    }

    #[test]
    fn evaluate_derives_chains_three_facts_regardless_of_declaration_order() {
        // Arrange.
        let def = r#"
source App from "**/*.app" {
  fact Route match "route" path:ident handler:ident
  fact Handler match "handler" name:ident service:ident
  fact Service match "service" name:ident owner:ident
}

derive Flow.RouteService from Flow.RouteHandler
  left join App.Service as s on (handler_service == name)

derive Flow.RouteHandler from App.Route
  join App.Handler as h on (handler == name) {
    handler_service = h.service
  }

error BAD_ROUTE_SERVICE
  for each r in Flow.RouteService
  where !r.s.matched || r.s.owner == "legacy"
  message "{r.path}:{r.handler_service}:{r.s.matched}:{r.s.owner}"
"#;
        let files = [(
            "App",
            [(
                "a.app",
                "route users GetUsers\nroute billing Charge\nroute health Ping\n\
                 handler GetUsers UserSvc\nhandler Charge BillingSvc\nhandler Ping MissingSvc\n\
                 service UserSvc platform\nservice BillingSvc legacy",
            )]
            .as_slice(),
        )];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(
            messages,
            vec!["billing:BillingSvc:true:legacy", "health:MissingSvc:false:"]
        );
    }

    #[test]
    fn evaluate_derives_feeds_group_rule_with_alias_key() {
        // Arrange.
        let def = r#"
source App from "**/*.app" {
  fact Route match "route" path:ident handler:ident
  fact Handler match "handler" name:ident owner:ident
}

derive Flow.RouteOwner from App.Route
  join App.Handler as h on (handler == name)

warn BUSY_OWNER
  group Flow.RouteOwner by (h.owner)
  where count() > 1
  message "{h.owner}:{count}"
"#;
        let files = [(
            "App",
            [(
                "a.app",
                "route a H1\nroute b H2\nroute c H3\nhandler H1 core\nhandler H2 core\nhandler H3 web",
            )]
            .as_slice(),
        )];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["core:2"]);
    }

    #[test]
    fn evaluate_derives_feeds_require_join_rule() {
        // Arrange.
        let def = r#"
source App from "**/*.app" {
  fact Route match "route" path:ident handler:ident
  fact Handler match "handler" name:ident service:ident
  fact Audit match "audit" service:ident
}

derive Flow.RouteHandler from App.Route
  join App.Handler as h on (handler == name) {
    service = h.service
  }

error UNAUDITED_ROUTE
  require Flow.RouteHandler matching App.Audit on (service)
  message "{service}"
"#;
        let files = [(
            "App",
            [(
                "a.app",
                "route users GetUsers\nroute billing Charge\n\
                 handler GetUsers UserSvc\nhandler Charge BillingSvc\n\
                 audit UserSvc",
            )]
            .as_slice(),
        )];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["BillingSvc"]);
    }

    #[test]
    fn lower_derived_rules_rejects_cyclic_dependencies() {
        // Arrange.
        let def = r#"
source App from "**/*.app" {
  fact A match "a" id:ident
}

derive Flow.X from Flow.Y
  join App.A as a on (id)

derive Flow.Y from Flow.X
  join App.A as a on (id)
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();

        // Act.
        let err = lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap_err();

        // Assert.
        assert!(err.message.contains("cyclic derived fact"));
    }

    #[test]
    fn lower_derived_rules_rejects_duplicate_default_alias_in_chain() {
        // Arrange.
        let def = r#"
source App from "**/*.app" {
  fact A match "a" id:ident
  fact B match "b" id:ident
  fact C match "c" id:ident
}

derive Flow.AB from App.A
  join App.B on (id)

derive Flow.ABC from Flow.AB
  join App.C on (id)
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();

        // Act.
        let err = lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap_err();

        // Assert.
        assert!(err.message.contains("collides with existing field 'right.matched'"));
    }

    #[test]
    fn lower_derived_rules_rejects_conflict_with_source_fact() {
        // Arrange.
        let def = r#"
source App from "**/*.app" {
  fact A match "a" id:ident
}

derive App.A from App.A
  join App.A as other on (id)
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();

        // Act.
        let err = lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap_err();

        // Assert.
        assert!(err.message.contains("conflicts with source fact"));
    }

    #[test]
    fn evaluate_derives_where_filters_joined_rows() {
        // Arrange.
        let def = r#"
source App from "**/*.app" {
  fact Item match "item" id:ident
  fact Flag match "flag" id:ident state:ident
}

derive Flow.ActiveItem from App.Item
  join App.Flag as f on (id)
  where f.state == "on"

info ACTIVE
  for each r in Flow.ActiveItem
  message "{r.id}"
"#;
        let files = [("App", [("a.app", "item x\nitem y\nflag x on\nflag y off")].as_slice())];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["x"]);
    }

    #[test]
    fn evaluate_derives_transitive_computes_reachability_and_depth() {
        // Arrange.
        let def = r#"
source Dep from "**/*.dep" {
  fact Edge match "edge" from:ident "->" to:ident
}

derive Dep.Reachable from Dep.Edge
  transitive on (to == from) as end

info REACH
  for each r in Dep.Reachable
  where r.from == "A"
  message "{r.from}->{r.end.to}:{r.depth}"
"#;
        let files = [("Dep", [("a.dep", "edge A -> B\nedge B -> C\nedge C -> D")].as_slice())];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["A->B:1", "A->C:2", "A->D:3"]);
    }

    #[test]
    fn evaluate_derives_transitive_detects_cycles_and_terminates() {
        // Arrange.
        let def = r#"
source Dep from "**/*.dep" {
  fact Edge match "edge" from:ident "->" to:ident
}

derive Dep.Cycles from Dep.Edge
  transitive on (to == from) as end
  where from == end.to

error CYCLE
  for each r in Dep.Cycles
  message "{r.from}:{r.depth}"
"#;
        let files = [("Dep", [("a.dep", "edge A -> B\nedge B -> C\nedge C -> A")].as_slice())];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["A:3", "B:3", "C:3"]);
    }

    #[test]
    fn evaluate_derives_transitive_detects_self_loop_at_depth_one() {
        // Arrange.
        let def = r#"
source Dep from "**/*.dep" {
  fact Edge match "edge" from:ident "->" to:ident
}

derive Dep.Cycles from Dep.Edge
  transitive as end on (to == from)
  where from == end.to

error SELF_LOOP
  for each r in Dep.Cycles
  message "{r.from}:{r.depth}"
"#;
        let files = [("Dep", [("a.dep", "edge A -> A")].as_slice())];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["A:1"]);
    }

    #[test]
    fn evaluate_derives_transitive_deduplicates_diamond_to_shortest_depth() {
        // Arrange.
        let def = r#"
source Dep from "**/*.dep" {
  fact Edge match "edge" from:ident "->" to:ident
}

derive Dep.Reachable from Dep.Edge
  transitive on (to == from) as end

info REACH
  for each r in Dep.Reachable
  where r.from == "S" && r.end.to == "D"
  message "{r.from}->{r.end.to}:{r.depth}"
"#;
        let files = [(
            "Dep",
            [(
                "a.dep",
                "edge S -> A\nedge A -> B\nedge A -> C\nedge B -> D\nedge C -> D",
            )]
            .as_slice(),
        )];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["S->D:3"]);
    }

    #[test]
    fn evaluate_derives_transitive_detects_indirect_layer_violation_after_join() {
        // Arrange.
        let def = r#"
source Arch from "**/*.arch" {
  fact Module match "module" name:ident layer:ident
  fact Edge match "dep" from:ident "->" to:ident
}

derive Arch.EdgeFrom from Arch.Edge
  join Arch.Module as src on (from == name)

derive Arch.LayeredEdge from Arch.EdgeFrom
  join Arch.Module as dst on (to == name)

derive Arch.Reachable from Arch.LayeredEdge
  transitive on (to == from) as end

error UI_REACHES_DB
  for each r in Arch.Reachable
  where r.src.layer == "UI" && r.end.dst.layer == "DB"
  message "{r.from}->{r.end.to}:{r.depth}"
"#;
        let files = [(
            "Arch",
            [(
                "arch.arch",
                "module Web UI\nmodule Api Service\nmodule Repo DB\ndep Web -> Api\ndep Api -> Repo",
            )]
            .as_slice(),
        )];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["Web->Repo:2"]);
    }

    #[test]
    fn evaluate_derives_transitive_supports_composite_keys_and_cross_file_edges() {
        // Arrange.
        let def = r#"
source Dep from "**/*.dep" {
  fact Edge match "edge" fp:ident fm:ident "->" tp:ident tm:ident
}

derive Dep.Cycles from Dep.Edge
  transitive on (tp == fp, tm == fm)
  where fp == right.tp && fm == right.tm

error CYCLE
  for each r in Dep.Cycles
  message "{r.file.path}:{r.fp}.{r.fm}:{r.depth}"
"#;
        let files = [(
            "Dep",
            [
                ("a.dep", "edge p a -> p b\nedge p a -> q b"),
                ("b.dep", "edge p b -> p a"),
            ]
            .as_slice(),
        )];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["a.dep:p.a:2", "b.dep:p.b:2"]);
    }

    #[test]
    fn lower_derived_rules_rejects_transitive_depth_field_collision() {
        // Arrange.
        let def = r#"
source Dep from "**/*.dep" {
  fact Edge match "edge" from:ident to:ident depth:ident
}

derive Dep.Reachable from Dep.Edge
  transitive on (to == from) as end
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();

        // Act.
        let err = lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap_err();

        // Assert.
        assert!(err.message.contains("collides with existing field 'depth'"));
    }

    #[test]
    fn lower_derived_rules_rejects_transitive_self_output_cycle() {
        // Arrange.
        let def = r#"
source Dep from "**/*.dep" {
  fact Edge match "edge" from:ident to:ident
}

derive Dep.Edge from Dep.Edge
  transitive on (to == from) as end
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();

        // Act.
        let err = lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap_err();

        // Assert.
        assert!(err.message.contains("conflicts with source fact"));
    }

    #[test]
    fn evaluate_derives_transitive_passes_multi_file_inline_test() {
        // Arrange.
        let def = r#"
source Dep from "**/*.dep" {
  fact Edge match "edge" from:ident "->" to:ident
}

derive Dep.Cycles from Dep.Edge
  transitive on (to == from) as end
  where from == end.to

error CYCLE
  for each r in Dep.Cycles
  where r.from == "A"
  message "Cycle on {r.from} ({r.depth} hops)."

test "Detects cross-file cycle" {
  file "a.dep" = """
    edge A -> B
  """;
  file "b.dep" = """
    edge B -> A
  """;
  expect CYCLE at 1
}
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();
        let derives = lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
        let rules = crate::CrossSourceRules {
            cross_plan: None,
            derives: &derives,
            joins: &[],
            groups: &[],
            queries: &lower_query_rules(&parsed.query_rules, &plans, &derives, &mut interner).unwrap(),
            require_any: &[],
        };

        // Act.
        let results = crate::run_multi_tests_with_rules(&plans, rules, &parsed.multi_tests, &interner);

        // Assert.
        assert_eq!(results[0].outcome, crate::TestOutcome::Passed);
    }

    #[test]
    fn evaluate_derives_transitive_max_depth_one_emits_direct_edges_only() {
        // Arrange.
        let def = r#"
source Dep from "**/*.dep" {
  fact Edge match "edge" from:ident "->" to:ident
}

derive Dep.Reachable from Dep.Edge
  transitive on (to == from) as end
  max depth 1

info REACH
  for each r in Dep.Reachable
  where r.from == "A"
  message "{r.from}->{r.end.to}:{r.depth}"
"#;
        let files = [("Dep", [("a.dep", "edge A -> B\nedge B -> C")].as_slice())];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["A->B:1"]);
    }

    #[test]
    fn evaluate_derives_transitive_max_depth_caps_reachability_and_cycles() {
        // Arrange.
        let def = r#"
source Dep from "**/*.dep" {
  fact Edge match "edge" from:ident "->" to:ident
}

derive Dep.Reachable from Dep.Edge
  transitive on (to == from) as end
  max depth 2

info REACH
  for each r in Dep.Reachable
  where r.from == "A"
  message "{r.from}->{r.end.to}:{r.depth}"
"#;
        let files = [("Dep", [("a.dep", "edge A -> B\nedge B -> C\nedge C -> A")].as_slice())];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["A->B:1", "A->C:2"]);
    }

    #[test]
    fn evaluate_derives_transitive_max_depth_reports_cycle_at_exact_limit() {
        // Arrange.
        let def = r#"
source Dep from "**/*.dep" {
  fact Edge match "edge" from:ident "->" to:ident
}

derive Dep.Cycles from Dep.Edge
  transitive on (to == from) as end
  max depth 3
  where from == end.to

error CYCLE
  for each r in Dep.Cycles
  where r.from == "A"
  message "{r.from}:{r.depth}"
"#;
        let files = [("Dep", [("a.dep", "edge A -> B\nedge B -> C\nedge C -> A")].as_slice())];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["A:3"]);
    }

    #[test]
    fn parse_derive_transitive_max_depth_rejects_zero() {
        // Arrange.
        let def = r#"
source Dep from "**/*.dep" {
  fact Edge match "edge" from:ident to:ident
}

derive Dep.Reachable from Dep.Edge
  transitive on (to == from)
  max depth 0
"#;

        // Act.
        let err = parse_definition_file(def).unwrap_err();

        // Assert.
        assert!(err.message.contains("max depth must be at least 1"));
    }

    #[test]
    fn parse_derive_transitive_max_depth_rejects_negative_value() {
        // Arrange.
        let def = r#"
source Dep from "**/*.dep" {
  fact Edge match "edge" from:ident to:ident
}

derive Dep.Reachable from Dep.Edge
  transitive on (to == from)
  max depth -2
"#;

        // Act.
        let err = parse_definition_file(def).unwrap_err();

        // Assert.
        assert!(err.message.contains("max depth must be at least 1"));
    }

    #[test]
    fn parse_derive_max_depth_rejects_non_transitive_join() {
        // Arrange.
        let def = r#"
source App from "**/*.app" {
  fact A match "a" id:ident
  fact B match "b" id:ident
}

derive Flow.AB from App.A
  join App.B as b on (id)
  max depth 2
"#;

        // Act.
        let err = parse_definition_file(def).unwrap_err();

        // Assert.
        assert!(err.message.contains("only be used on 'transitive' derive rules"));
    }

    #[test]
    fn evaluate_derives_union_combines_sources_without_dedup_in_deterministic_order() {
        // Arrange.
        let def = r#"
source CSharp from "**/*.cs" {
  fact Permission match "perm" name:ident
}

source Rego from "**/*.rego" {
  fact Permission match "allow" name:ident
}

source Terraform from "**/*.tf" {
  fact Permission match "grant" name:ident
}

derive All.Permission from CSharp.Permission
  union Rego.Permission
  union Terraform.Permission

info FOUND
  for each p in All.Permission
  message "{p.name}@{p.file.path}:{p.line}"
"#;
        let files = [
            ("CSharp", [("c/a.cs", "perm admin\nperm read")].as_slice()),
            ("Rego", [("a/policy.rego", "allow admin")].as_slice()),
            ("Terraform", [("b/main.tf", "grant read")].as_slice()),
        ];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(
            messages,
            vec![
                "admin@a/policy.rego:1",
                "read@b/main.tf:1",
                "admin@c/a.cs:1",
                "read@c/a.cs:2",
            ]
        );
    }

    #[test]
    fn evaluate_derives_union_preserves_original_source_and_span() {
        // Arrange.
        let def = r#"
source Left from "**/*.left" {
  fact Item match "item" name:ident
}

source Right from "**/*.right" {
  fact Item match "entry" name:ident
}

derive All.Item from Left.Item
  union Right.Item

info ITEM
  for each x in All.Item
  message "{x.name}:{x.file.path}:{x.line}:{x.end_line}"
"#;
        let files = [
            ("Left", [("a.left", "item one")].as_slice()),
            ("Right", [("b.right", "\n\nentry two")].as_slice()),
        ];
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let mut plans = Vec::new();
        let mut sources = SourceTable::new();
        let mut facts_by_source = BTreeMap::new();
        for source_ast in parsed.all_sources() {
            let plan = lower_source(source_ast, &mut interner).unwrap();
            let mut extracted = Vec::new();
            if let Some((_, list)) = files.iter().find(|(name, _)| *name == source_ast.name) {
                for &(path, text) in *list {
                    let id = sources.add(path, text);
                    extracted.extend(extract_facts(&plan, sources.get(id)).unwrap());
                }
            }
            facts_by_source.insert(source_ast.name.clone(), extracted);
            plans.push(plan);
        }
        let derives = lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
        let queries = lower_query_rules(&parsed.query_rules, &plans, &derives, &mut interner).unwrap();

        // Act.
        evaluate_derives(&derives, &mut facts_by_source).unwrap();
        let diagnostics = evaluate_queries(&queries, &facts_by_source).unwrap();

        // Assert.
        let second = diagnostics[1].location.unwrap();
        assert_eq!(sources.get(second.source).path(), "b.right");
        assert_eq!(sources.get(second.source).position(second.span.start).line, 3);
    }

    #[test]
    fn lower_derived_rules_union_rejects_missing_and_extra_fields() {
        // Arrange.
        let def = r#"
source CSharp from "**/*.cs" {
  fact Permission match "perm" name:ident scope:ident
}

source Rego from "**/*.rego" {
  fact Permission match "allow" name:ident role:ident
}

derive All.Permission from CSharp.Permission
  union Rego.Permission
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();

        // Act.
        let err = lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap_err();

        // Assert.
        assert!(err.message.contains("Rego.Permission"));
        assert!(err.message.contains("missing [scope]"));
        assert!(err.message.contains("extra [role]"));
    }

    #[test]
    fn evaluate_derives_union_applies_where_and_computed_fields() {
        // Arrange.
        let def = r#"
source A from "**/*.a" {
  fact Item match "item" name:ident kind:ident
}

source B from "**/*.b" {
  fact Item match "item" name:ident kind:ident
}

derive All.Active from A.Item
  union B.Item
  where kind == "active"
{
  label = name + ":" + file.ext
}

info ACTIVE
  for each x in All.Active
  message "{x.label}"
"#;
        let files = [
            ("A", [("one.a", "item alpha active\nitem beta old")].as_slice()),
            ("B", [("two.b", "item gamma active")].as_slice()),
        ];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["alpha:a", "gamma:b"]);
    }

    #[test]
    fn evaluate_derives_union_orders_derived_inputs_topologically_and_feeds_group() {
        // Arrange.
        let def = r#"
source A from "**/*.a" {
  fact Edge match "edge" from:ident "->" to:ident
}

source B from "**/*.b" {
  fact Edge match "link" from:ident "->" to:ident
}

derive Graph.AllEdges from Graph.DirectA
  union B.Edge

derive Graph.DirectA from A.Edge
  union A.Edge
  where from == "never"

error DUP_TARGET
  group Graph.AllEdges by (to)
  where count() > 1
  message "target={to} count={count()}"
"#;
        let files = [
            ("A", [("a.a", "edge X -> Y")].as_slice()),
            ("B", [("b.b", "link Y -> Z\nlink W -> Z")].as_slice()),
        ];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["target=Z count=2"]);
    }

    #[test]
    fn evaluate_derives_union_from_derived_input_feeds_transitive_reachability() {
        // Arrange.
        let def = r#"
source A from "**/*.a" {
  fact Edge match "edge" from:ident "->" to:ident
}

source B from "**/*.b" {
  fact Edge match "link" from:ident "->" to:ident
}

source C from "**/*.c" {
  fact Edge match "jump" from:ident "->" to:ident
}

derive Graph.Reach from Graph.AllEdges
  transitive on (to == from) as end
  where from == "X"

derive Graph.AllEdges from Graph.AB
  union C.Edge

derive Graph.AB from A.Edge
  union B.Edge

info REACH
  for each r in Graph.Reach
  message "{r.from}->{r.end.to}:{r.depth}"
"#;
        let files = [
            ("A", [("a.a", "edge X -> Y")].as_slice()),
            ("B", [("b.b", "link Y -> Z")].as_slice()),
            ("C", [("c.c", "jump Z -> W")].as_slice()),
        ];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["X->Y:1", "X->Z:2", "X->W:3"]);
    }

    #[test]
    fn lower_derived_rules_union_detects_dependency_cycle() {
        // Arrange.
        let def = r#"
source A from "**/*.a" {
  fact Item match "item" name:ident
}

derive G.One from G.Two
  union A.Item

derive G.Two from G.One
  union A.Item
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();

        // Act.
        let err = lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap_err();

        // Assert.
        assert!(err.message.contains("cyclic derived fact dependency"));
    }

    #[test]
    fn lower_derived_rules_rejects_duplicate_union_output() {
        // Arrange.
        let def = r#"
source A from "**/*.a" {
  fact Item match "item" name:ident
}

source B from "**/*.b" {
  fact Item match "item" name:ident
}

derive All.Item from A.Item
  union B.Item

derive All.Item from B.Item
  union A.Item
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();

        // Act.
        let err = lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap_err();

        // Assert.
        assert!(err.message.contains("duplicate derived fact 'All.Item'"));
    }

    #[test]
    fn parse_and_lower_union_as_fact_and_capture_name_succeeds() {
        // Arrange.
        let def = r#"
source S from "**/*.s" {
  fact union match "kind" union:ident
}

source T from "**/*.t" {
  fact union match "other" union:ident
}

derive All.union from S.union
  union T.union

info SEEN
  for each u in All.union
  message "{u.union}"
"#;
        let files = [
            ("S", [("a.s", "kind alpha")].as_slice()),
            ("T", [("b.t", "other beta")].as_slice()),
        ];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["alpha", "beta"]);
    }

    #[test]
    fn evaluate_derives_start_and_end_compare_numerically_on_same_line() {
        // Arrange.
        let def = r#"
source S from "**/*.s" {
  fact A match "a" ":" name:ident
  fact B match "b" ":" name:ident
}

derive Pair.After from S.A
  join S.B as r on (file.path)
  where r.start > start

info ORDERED
  for each p in Pair.After
  message "{p.name}({p.start}..{p.end})<{p.r.name}({p.r.start}..{p.r.end})"
"#;
        // "xxxxxx a:first b:second" -> a:first at 7..14, b:second at 15..23
        let files = [("S", [("x.s", "xxxxxx a:first b:second")].as_slice())];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["first(7..14)<second(15..23)"]);
    }

    #[test]
    fn evaluate_derives_left_join_defaults_unmatched_start_and_end_to_zero() {
        // Arrange.
        let def = r#"
source S from "**/*.s" {
  fact A match "a" id:ident
  fact B match "b" id:ident
}

derive Pair.AB from S.A
  left join S.B as r on (id)

info UNMATCHED
  for each p in Pair.AB
  message "{p.r.start}..{p.r.end}"
"#;
        let files = [("S", [("x.s", "a one")].as_slice())];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["0..0"]);
    }

    #[test]
    fn evaluate_derives_int_captures_compare_and_calculate_numerically() {
        // Arrange.
        let def = r#"
source T from "**/*.t" {
  fact P match "p" a:int b:int {
    sum_ab = a + b
    diff_ab = a - b
    plus_one = a + 1
    minus_one = a - 1
  }
}

info ORDER
  for each f in T.P
  where f.a > f.b
  message "{f.a}>{f.b}"

info MATH
  for each f in T.P
  where f.sum_ab == 90 && f.diff_ab == 30 && f.plus_one == 61 && f.minus_one == 59
  message "{f.a},{f.b}"
"#;
        let files = [("T", [("a.t", "p 9 10\np 10 9\np 60 30")].as_slice())];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["10>9", "60>30", "60,30"]);
    }

    #[test]
    fn evaluate_derives_highest_int_capture_with_left_join_returns_sixty() {
        // Arrange.
        let def = r#"
source S from "**/*.s" {
  fact Num match "n" n:int
}

derive S.HasLarger from S.Num
  join S.Num as r on (file.path)
  where n < r.n

derive S.Max from S.Num
  left join S.HasLarger as h on (n)
  where !h.matched

info MAX
  for each m in S.Max
  message "{m.n}"
"#;
        let files = [("S", [("a.s", "n 9\nn 10\nn 60")].as_slice())];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["60"]);
    }

    #[test]
    fn evaluate_derives_int_capture_preserves_leading_zeros_and_semantics_through_chain() {
        // Arrange.
        let def = r#"
source A from "**/*.a" {
  fact N match "n" v:int {
    copy = v
  }
}

source B from "**/*.b" {
  fact N match "m" v:int {
    copy = v
  }
}

derive U.All from A.N
  union B.N

derive T.Step from U.All
  transitive on (v == v) as end
  max depth 1

info OUT
  for each r in T.Step
  where r.copy > 5 && r.end.copy > 5 && r.copy + 3 == 10
  message "{r.v}:{r.copy}"
"#;
        let files = [("A", [("a.a", "n 007")].as_slice())];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["007:007"]);
    }

    #[test]
    fn evaluate_derives_int_capture_overflow_returns_eval_error() {
        // Arrange.
        let def = r#"
source T from "**/*.t" {
  fact P match "p" a:int b:int
}

info CMP
  for each f in T.P
  where f.a > f.b
  message "{f.a}"
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();
        let mut sources = SourceTable::new();
        let id = sources.add("a.t", "p 99999999999999999999 1");
        let facts = BTreeMap::from([("T".to_string(), extract_facts(&plans[0], sources.get(id)).unwrap())]);
        let derives = lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
        let queries = lower_query_rules(&parsed.query_rules, &plans, &derives, &mut interner).unwrap();

        // Act.
        let errors = evaluate_queries(&queries, &facts).unwrap_err();

        // Assert.
        assert_eq!(errors.len(), 1);
        assert!(errors[0].message.contains("integer overflow"));
    }

    #[test]
    fn evaluate_derives_str_and_ident_digit_captures_stay_text_and_alt_int_tracks_dynamically() {
        // Arrange.
        let def = r#"
source T from "**/*.t" {
  fact S match "s" a:str b:str {
    joined = a + b
  }
  fact I match "i" a:ident b:ident
  fact V match "v" a:(int | str) b:(int | str)
}

info STR_TEXT
  for each f in T.S
  where f.a > f.b
  message "{f.joined}"

info IDENT_TEXT
  for each f in T.I
  where f.a > f.b
  message "{f.a}>{f.b}"

info ALT_INT
  for each f in T.V
  where f.a + f.b == 19
  message "{f.a}+{f.b}"
"#;
        let files = [("T", [("a.t", "s \"9\" \"10\"\ni a9 a10\nv 9 10")].as_slice())];

        // Act.
        let diagnostics = run_pipeline(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(messages, vec!["\"9\"\"10\"", "a9>a10", "9+10"]);
    }
}
