// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Evaluates cross-fact expressions (`exists`, `count`, `lookup`), deferred computed fields, and deferred rules.
use std::cmp::Reverse;
use std::collections::BTreeMap;

use super::derive::evaluate_single_derive;
use super::join::META_FIELDS;
use super::{EvalError, FactInstance};
use crate::{
    CrossEvalPlan, CrossEvalStep, CrossFactCtx, CrossFactQuery, DerivedRule, Diagnostic, EvalCtx, IgnoreRules,
    Interner, JoinRelation, SourcePlan, Value,
};

/// Evaluates `exists <relation> Source.Fact [on (...)]` as a boolean value.
pub(crate) fn eval_cross_fact_exists(query: &CrossFactQuery, ctx: &EvalCtx<'_>) -> Result<Value, String> {
    let matches = find_matching_facts(query, ctx)?;

    Ok(Value::Bool(!matches.is_empty()))
}

/// Evaluates `count(<relation> Source.Fact [on (...)])` as an integer value.
pub(crate) fn eval_cross_fact_count(query: &CrossFactQuery, ctx: &EvalCtx<'_>) -> Result<Value, String> {
    let matches = find_matching_facts(query, ctx)?;

    Ok(Value::Int(matches.len() as i64))
}

/// Evaluates `lookup(<relation> Source.Fact [on (...)], field)` from the first matching target fact.
pub(crate) fn eval_cross_fact_lookup(
    query: &CrossFactQuery,
    field: &str,
    ctx: &EvalCtx<'_>,
) -> Result<Value, String> {
    let matches = find_matching_facts(query, ctx)?;

    let Some(first) = matches.first() else {
        return Ok(default_field_value(field));
    };

    first
        .get(field)
        .ok_or_else(|| format!("missing field '{field}' on '{}.{}'", query.source, query.fact))
}

fn default_field_value(field: &str) -> Value {
    if matches!(field, "line" | "end_line") {
        Value::Int(0)
    } else {
        Value::Str(String::new())
    }
}

fn find_matching_facts<'a>(query: &CrossFactQuery, ctx: &EvalCtx<'a>) -> Result<Vec<&'a FactInstance>, String> {
    let Some(cross) = ctx.cross_facts else {
        return Err("cross-fact expression cannot be evaluated without cross-source context".to_string());
    };

    let Some(target_all) = cross.facts_by_source.get(&query.source) else {
        return Ok(Vec::new());
    };

    let current = cross.current_fact;
    let same_kind = cross.current_source == query.source && current.fact_name == query.fact;

    let mut matches: Vec<&'a FactInstance> = match query.relation {
        JoinRelation::Matching => {
            let mut left_key = Vec::with_capacity(query.on.len());
            for pair in &query.on {
                let val = lookup_left_key(&pair.left, ctx, current)
                    .ok_or_else(|| format!("missing join key field '{}'", pair.left))?;
                left_key.push(value_to_key(val));
            }

            target_all
                .iter()
                .filter(|cand| cand.fact_name == query.fact)
                .filter(|cand| !(same_kind && cand.file_path == current.file_path && cand.span == current.span))
                .filter(|cand| key_matches(cand, &query.on, &left_key))
                .collect()
        }
        relation => target_all
            .iter()
            .filter(|cand| cand.fact_name == query.fact && cand.file_path == current.file_path)
            .filter(|cand| !(same_kind && cand.span == current.span))
            .filter(|cand| positional_matches(relation, current, cand))
            .collect(),
    };

    sort_matches(query.relation, &mut matches);

    Ok(matches)
}

fn lookup_left_key(name: &str, ctx: &EvalCtx<'_>, current: &FactInstance) -> Option<Value> {
    if let Some(val) = ctx.values.and_then(|values| values.get(name)) {
        return Some(val.clone());
    }

    current.get(name)
}

fn key_matches(cand: &FactInstance, pairs: &[crate::DerivedKeyPair], left_key: &[String]) -> bool {
    for (pair, expected) in pairs.iter().zip(left_key) {
        let Some(val) = cand.get(&pair.right) else {
            return false;
        };
        if value_to_key(val) != *expected {
            return false;
        }
    }

    true
}

fn positional_matches(relation: JoinRelation, current: &FactInstance, other: &FactInstance) -> bool {
    match relation {
        JoinRelation::Within => other.span.start <= current.span.start && current.span.end <= other.span.end,
        JoinRelation::Before => current.span.end <= other.span.start,
        JoinRelation::After => other.span.end <= current.span.start,
        JoinRelation::SameLine => current.line <= other.end_line && other.line <= current.end_line,
        JoinRelation::Adjacent => {
            current.end_line.checked_add(1) == Some(other.line) || other.end_line.checked_add(1) == Some(current.line)
        }
        JoinRelation::Matching => false,
    }
}

fn sort_matches(relation: JoinRelation, matches: &mut [&FactInstance]) {
    match relation {
        JoinRelation::Within => {
            matches.sort_by_key(|cand| (cand.span.end - cand.span.start, Reverse(cand.span.start)));
        }
        JoinRelation::Before => {
            matches.sort_by_key(|cand| (cand.span.start, cand.span.end));
        }
        JoinRelation::After => {
            matches.sort_by_key(|cand| (Reverse(cand.span.end), Reverse(cand.span.start)));
        }
        JoinRelation::Matching | JoinRelation::SameLine | JoinRelation::Adjacent => {
            matches.sort_by(|a, b| a.file_path.cmp(&b.file_path).then_with(|| a.span.start.cmp(&b.span.start)));
        }
    }
}

fn value_to_key(val: Value) -> String {
    match val {
        Value::Str(text) => text,
        Value::Int(num) => num.to_string(),
        Value::Bool(flag) => flag.to_string(),
    }
}

/// Evaluates deferred cross-fact computed fields and `derive` rules in unified topological order.
pub fn evaluate_cross_plan(
    cross_plan: &CrossEvalPlan,
    plans: &[SourcePlan],
    derives: &[DerivedRule],
    facts_by_source: &mut BTreeMap<String, Vec<FactInstance>>,
) -> Result<(), Vec<EvalError>> {
    let mut errors = Vec::new();

    for step in &cross_plan.steps {
        match step {
            CrossEvalStep::FactField {
                source,
                fact,
                source_index,
                fact_index,
                field_index,
            } => {
                let computed = &plans[*source_index].facts[*fact_index].deferred_computed[*field_index];
                evaluate_deferred_field(source, fact, computed, facts_by_source, &mut errors);
            }
            CrossEvalStep::Derive(index) => {
                let rule = &derives[*index];
                let produced = evaluate_single_derive(rule, facts_by_source, &mut errors);
                facts_by_source
                    .entry(rule.output_source.clone())
                    .or_default()
                    .extend(produced);
            }
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(())
}

fn evaluate_deferred_field(
    source_name: &str,
    fact_name: &str,
    computed: &crate::ComputedField,
    facts_by_source: &mut BTreeMap<String, Vec<FactInstance>>,
    errors: &mut Vec<EvalError>,
) {
    let Some(source_facts) = facts_by_source.get(source_name) else {
        return;
    };

    let mut updates: Vec<(usize, Value)> = Vec::new();
    let empty_caps = BTreeMap::new();

    for (idx, fact) in source_facts.iter().enumerate() {
        if fact.fact_name != fact_name {
            continue;
        }

        let mut values = fact.fields.clone();
        for meta in META_FIELDS {
            if let Some(val) = fact.get(meta) {
                values.insert(meta.to_string(), val);
            }
        }

        let ctx = EvalCtx {
            captures: &empty_caps,
            values: Some(&values),
            source: "",
            ignore: IgnoreRules::default(),
            patterns: &[],
            cross_facts: Some(CrossFactCtx {
                facts_by_source,
                current_source: source_name,
                current_fact: fact,
            }),
        };

        match computed.expr.eval_with(ctx) {
            Ok(value) => updates.push((idx, value)),
            Err(message) => {
                errors.push(EvalError::for_subject(
                    fact.file_path.clone(),
                    fact.span,
                    format!("{fact_name}.{}", computed.name),
                    message,
                ));
            }
        }
    }

    if let Some(source_facts) = facts_by_source.get_mut(source_name) {
        for (idx, value) in updates {
            source_facts[idx].fields.insert(computed.name.clone(), value);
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

    for plan in plans {
        let source_name = interner.resolve(plan.name);
        let Some(all_facts) = facts_by_source.get(source_name) else {
            continue;
        };

        for rule in plan.fact_rules.iter().filter(|rule| rule.deferred) {
            let mut matching: Vec<&FactInstance> = all_facts
                .iter()
                .filter(|fact| fact.fact_name == rule.fact_name && !rule.is_excluded(&fact.file_path))
                .collect();
            matching.sort_by(|a, b| a.file_path.cmp(&b.file_path).then_with(|| a.span.start.cmp(&b.span.start)));

            for fact in matching {
                let mut values = BTreeMap::new();
                for meta in META_FIELDS {
                    if let Some(val) = fact.get(meta) {
                        values.insert(format!("{}.{meta}", rule.var), val);
                    }
                }
                for (name, val) in &fact.fields {
                    values.insert(format!("{}.{name}", rule.var), val.clone());
                }

                if let Some(filter) = &rule.filter {
                    let ctx = EvalCtx {
                        captures: &empty_caps,
                        values: Some(&values),
                        source: "",
                        ignore: IgnoreRules::default(),
                        patterns: &[],
                        cross_facts: Some(CrossFactCtx {
                            facts_by_source,
                            current_source: source_name,
                            current_fact: fact,
                        }),
                    };
                    match filter.try_matches_with(ctx) {
                        Ok(true) => {}
                        Ok(false) => continue,
                        Err(message) => {
                            errors.push(EvalError::for_rule(
                                fact.file_path.clone(),
                                fact.span,
                                rule.id,
                                message,
                            ));
                            continue;
                        }
                    }
                }

                diagnostics.push(Diagnostic {
                    rule_id: rule.id,
                    severity: rule.severity,
                    source: fact.source_id,
                    span: fact.span,
                    message: rule.message.render_values(&values),
                    why: rule.why.as_ref().map(|tpl| tpl.render_values(&values)),
                });
            }
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(diagnostics)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{evaluate_cross_plan, evaluate_deferred_fact_rules};
    use crate::{
        Diagnostic, Interner, SourceTable, Value, evaluate_queries, evaluate_unique, extract_facts,
        lower_cross_fact_plan, lower_derived_rules, lower_query_rules, lower_source, parse_definition_file,
    };

    struct RunResult {
        facts: BTreeMap<String, Vec<crate::FactInstance>>,
        diagnostics: Vec<Diagnostic>,
        interner: Interner,
    }

    fn run_suite(definition: &str, files: &[(&str, &str)]) -> RunResult {
        let parsed = parse_definition_file(definition).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();
        let derives = lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
        let cross_plan = lower_cross_fact_plan(&plans, &derives, &interner).unwrap();
        let queries = lower_query_rules(&parsed.query_rules, &plans, &derives, &mut interner).unwrap();

        let mut sources = SourceTable::new();
        for (path, text) in files {
            sources.add(*path, *text);
        }

        let mut facts = BTreeMap::new();
        for plan in &plans {
            let name = interner.resolve(plan.name).to_string();
            let mut extracted = Vec::new();
            for file in sources.iter().filter(|file| plan.matches_path(file.path())) {
                extracted.extend(extract_facts(plan, file).unwrap());
            }
            facts.insert(name, extracted);
        }

        evaluate_cross_plan(&cross_plan, &plans, &derives, &mut facts).unwrap();

        let mut diagnostics = evaluate_deferred_fact_rules(&plans, &interner, &facts).unwrap();
        for plan in &plans {
            if !plan.unique_rules.is_empty() {
                let name = interner.resolve(plan.name);
                diagnostics.extend(evaluate_unique(plan, &facts[name]).unwrap());
            }
        }
        diagnostics.extend(evaluate_queries(&queries, &facts).unwrap());

        RunResult {
            facts,
            diagnostics,
            interner,
        }
    }

    fn compile_err(definition: &str) -> String {
        let parsed = parse_definition_file(definition).unwrap();
        let mut interner = Interner::new();
        let mut plans = Vec::new();
        for src in parsed.all_sources() {
            match lower_source(src, &mut interner) {
                Ok(plan) => plans.push(plan),
                Err(err) => return err.message,
            }
        }
        let derives = match lower_derived_rules(&parsed.derive_rules, &plans, &interner) {
            Ok(derives) => derives,
            Err(err) => return err.message,
        };
        if let Err(err) = lower_cross_fact_plan(&plans, &derives, &interner) {
            return err.message;
        }
        if let Err(err) = lower_query_rules(&parsed.query_rules, &plans, &derives, &mut interner) {
            return err.message;
        }
        if let Err(err) = crate::lower_join_rules_with_derived(&parsed.join_rules, &plans, &derives, &mut interner) {
            return err.message;
        }
        if let Err(err) = crate::lower_group_rules_with_derived(&parsed.group_rules, &plans, &derives, &mut interner) {
            return err.message;
        }
        panic!("expected a lowering error");
    }

    #[test]
    fn evaluate_cross_plan_exists_matching_sets_bool_across_sources() {
        // Arrange.
        let def = r#"
source Routes from "**/*.api" {
  fact Route match verb:ident path:ident {
    has_doc = exists matching Docs.Doc on (verb, path)
  }
}
source Docs from "**/*.md" {
  fact Doc match verb:ident path:ident
}
"#;

        // Act.
        let out = run_suite(
            def,
            &[("routes.api", "GET users\nPOST orders"), ("docs.md", "GET users")],
        );
        let routes = &out.facts["Routes"];

        // Assert.
        assert_eq!(
            (routes[0].get("has_doc"), routes[1].get("has_doc")),
            (Some(Value::Bool(true)), Some(Value::Bool(false)))
        );
    }

    #[test]
    fn evaluate_cross_plan_count_matching_counts_all_matching_facts() {
        // Arrange.
        let def = r#"
source Routes from "**/*.api" {
  fact Route match path:ident {
    doc_count = count(matching Docs.Doc on (path))
  }
}
source Docs from "**/*.md" {
  fact Doc match path:ident tag:ident
}
"#;

        // Act.
        let out = run_suite(
            def,
            &[
                ("routes.api", "users\norders\nhealth"),
                ("docs.md", "users v1\nusers v2\norders v1"),
            ],
        );
        let routes = &out.facts["Routes"];

        // Assert.
        assert_eq!(
            (
                routes[0].get("doc_count"),
                routes[1].get("doc_count"),
                routes[2].get("doc_count"),
            ),
            (Some(Value::Int(2)), Some(Value::Int(1)), Some(Value::Int(0)))
        );
    }

    #[test]
    fn evaluate_cross_plan_lookup_matching_reads_renamed_key_and_chains_computed_field() {
        // Arrange.
        let def = r#"
source Routes from "**/*.api" {
  fact Route match path:ident handler:ident {
    service = lookup(matching Handlers.Handler on (handler == name), service).lower()
    is_legacy = lookup(matching Services.Service on (service == name), owner) == "legacy"
    missing_line = lookup(matching Services.Service on (service == name), line)
  }
}
source Handlers from "**/*.cs" {
  fact Handler match name:ident service:ident
}
source Services from "**/*.svc" {
  fact Service match name:ident owner:ident
}
"#;

        // Act.
        let out = run_suite(
            def,
            &[
                ("routes.api", "users GetUsers\nhealth Ping"),
                ("handlers.cs", "GetUsers Billing"),
                ("services.svc", "billing legacy"),
            ],
        );
        let routes = &out.facts["Routes"];

        // Assert.
        assert_eq!(
            (
                routes[0].get("service"),
                routes[0].get("is_legacy"),
                routes[0].get("missing_line"),
                routes[1].get("service"),
                routes[1].get("is_legacy"),
                routes[1].get("missing_line"),
            ),
            (
                Some(Value::Str("billing".to_string())),
                Some(Value::Bool(true)),
                Some(Value::Int(1)),
                Some(Value::Str(String::new())),
                Some(Value::Bool(false)),
                Some(Value::Int(0)),
            )
        );
    }

    #[test]
    fn evaluate_cross_plan_lookup_within_picks_innermost_container_in_same_file() {
        // Arrange.
        let def = r#"
source Code from "**/*.txt" {
  fact Block match "block" name:ident braces
  fact Call match "call" id:ident {
    enclosing = lookup(within Code.Block, name)
    in_block = exists within Code.Block
  }
}
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();
        let derives = lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
        let cross_plan = lower_cross_fact_plan(&plans, &derives, &interner).unwrap();

        let make = |name: &str, path: &str, start: u32, end: u32, field: (&str, &str)| {
            let mut fields = BTreeMap::new();
            fields.insert(field.0.to_string(), Value::Str(field.1.to_string()));
            crate::FactInstance {
                fact_name: name.to_string(),
                source_id: crate::SourceId(0),
                file_path: path.to_string(),
                file_dir: String::new(),
                file_name: path.to_string(),
                file_ext: "txt".to_string(),
                line: 1,
                end_line: 1,
                span: crate::Span::new(start, end),
                fields,
            }
        };

        let mut facts = BTreeMap::new();
        facts.insert(
            "Code".to_string(),
            vec![
                make("Block", "a.txt", 0, 100, ("name", "outer")),
                make("Block", "a.txt", 20, 60, ("name", "inner")),
                make("Call", "a.txt", 30, 40, ("id", "one")),
                make("Call", "a.txt", 110, 120, ("id", "two")),
                make("Call", "b.txt", 30, 40, ("id", "three")),
            ],
        );

        // Act.
        evaluate_cross_plan(&cross_plan, &plans, &derives, &mut facts).unwrap();
        let calls: Vec<_> = facts["Code"]
            .iter()
            .filter(|fact| fact.fact_name == "Call")
            .collect();

        // Assert.
        assert_eq!(
            (
                calls[0].get("enclosing"),
                calls[0].get("in_block"),
                calls[1].get("enclosing"),
                calls[1].get("in_block"),
                calls[2].get("enclosing"),
            ),
            (
                Some(Value::Str("inner".to_string())),
                Some(Value::Bool(true)),
                Some(Value::Str(String::new())),
                Some(Value::Bool(false)),
                Some(Value::Str(String::new())),
            )
        );
    }

    #[test]
    fn evaluate_cross_plan_positional_relations_resolve_nearest_neighbors() {
        // Arrange.
        let def = r##"
source Code from "**/*.txt" {
  fact Tag match "#" name:ident
  fact Item match "item" id:ident {
    prev_tag = lookup(after Code.Tag, name)
    next_tag = lookup(before Code.Tag, name)
    same_line_tag = lookup(same line as Code.Tag, name)
    adj_tag = lookup(adjacent to Code.Tag, name)
  }
}
"##;

        // Act.
        let out = run_suite(def, &[("a.txt", "#first\n#second\nitem x #inline\n#after")]);
        let item = out.facts["Code"]
            .iter()
            .find(|fact| fact.fact_name == "Item")
            .unwrap();

        // Assert.
        assert_eq!(
            (
                item.get("prev_tag"),
                item.get("next_tag"),
                item.get("same_line_tag"),
                item.get("adj_tag"),
            ),
            (
                Some(Value::Str("second".to_string())),
                Some(Value::Str("inline".to_string())),
                Some(Value::Str("inline".to_string())),
                Some(Value::Str("second".to_string())),
            )
        );
    }

    #[test]
    fn evaluate_cross_plan_same_fact_query_excludes_self() {
        // Arrange.
        let def = r#"
source Items from "**/*.txt" {
  fact Item match name:ident {
    dup_count = count(matching Items.Item on (name))
    has_dup = exists matching Items.Item on (name)
  }
}
"#;

        // Act.
        let out = run_suite(def, &[("items.txt", "alpha beta alpha")]);
        let items = &out.facts["Items"];

        // Assert.
        assert_eq!(
            (
                items[0].get("dup_count"),
                items[0].get("has_dup"),
                items[1].get("dup_count"),
                items[1].get("has_dup"),
            ),
            (
                Some(Value::Int(1)),
                Some(Value::Bool(true)),
                Some(Value::Int(0)),
                Some(Value::Bool(false)),
            )
        );
    }

    #[test]
    fn evaluate_cross_plan_deferred_source_fact_rule_and_unique_use_cross_computed_fields() {
        // Arrange.
        let def = r#"
source Routes from "**/*.api" {
  fact Route match verb:ident path:ident {
    has_doc = exists matching Docs.Doc on (verb, path)
    owner = lookup(matching Docs.Doc on (verb, path), owner)
  }
  warn UNDOCUMENTED for each r in Route where !r.has_doc message "Undocumented {r.verb} {r.path}."
  error DUP_OWNER unique Route by (owner) message "Duplicate owner {owner}."
}
source Docs from "**/*.md" {
  fact Doc match verb:ident path:ident owner:ident
}
"#;

        // Act.
        let out = run_suite(
            def,
            &[
                ("routes.api", "GET users\nPOST orders\nDELETE temp"),
                ("docs.md", "GET users teamA\nPOST orders teamA"),
            ],
        );
        let ids: Vec<_> = out
            .diagnostics
            .iter()
            .map(|diag| out.interner.resolve(diag.rule_id).to_string())
            .collect();

        // Assert.
        assert_eq!(ids, vec!["UNDOCUMENTED", "DUP_OWNER"]);
    }

    #[test]
    fn evaluate_cross_plan_cross_fact_exprs_work_in_derive_and_top_level_query() {
        // Arrange.
        let def = r#"
source Routes from "**/*.api" {
  fact Route match path:ident handler:ident
}
source Handlers from "**/*.cs" {
  fact Handler match name:ident service:ident
}
source Docs from "**/*.md" {
  fact Doc match path:ident
}
derive Flow.RouteHandler from Routes.Route
  join Handlers.Handler as h on (handler == name) {
    documented = exists matching Docs.Doc on (path)
  }
warn MISSING_DOC
  for each r in Flow.RouteHandler
  where !exists matching Docs.Doc on (r.path == path)
  message "Missing doc for {r.path}."
"#;

        // Act.
        let out = run_suite(
            def,
            &[
                ("routes.api", "users GetUsers\norders GetOrders"),
                ("handlers.cs", "GetUsers billing\nGetOrders billing"),
                ("docs.md", "users"),
            ],
        );
        let derived = &out.facts["Flow"];

        // Assert.
        assert_eq!(
            (
                derived[0].get("documented"),
                derived[1].get("documented"),
                out.diagnostics.len(),
                out.diagnostics[0].message.as_str(),
            ),
            (
                Some(Value::Bool(true)),
                Some(Value::Bool(false)),
                1,
                "Missing doc for orders.",
            )
        );
    }

    #[test]
    fn lower_cross_fact_plan_rejects_cyclic_computed_fields() {
        // Arrange.
        let def = r#"
source A from "**/*.a" {
  fact Foo match name:ident {
    x = lookup(matching B.Bar on (name), y)
  }
}
source B from "**/*.b" {
  fact Bar match name:ident {
    y = lookup(matching A.Foo on (name), x)
  }
}
"#;

        // Act.
        let err = compile_err(def);

        // Assert.
        assert!(err.contains("cyclic cross-fact computed field dependency"), "got: {err}");
    }

    #[test]
    fn lower_cross_fact_plan_rejects_unknown_lookup_field() {
        // Arrange.
        let def = r#"
source Routes from "**/*.api" {
  fact Route match path:ident {
    owner = lookup(matching Docs.Doc on (path), missing)
  }
}
source Docs from "**/*.md" {
  fact Doc match path:ident
}
"#;

        // Act.
        let err = compile_err(def);

        // Assert.
        assert!(err.contains("unknown field 'missing' on 'Docs.Doc'"), "got: {err}");
    }

    #[test]
    fn lower_cross_fact_plan_rejects_unknown_right_join_key() {
        // Arrange.
        let def = r#"
source Routes from "**/*.api" {
  fact Route match path:ident {
    ok = exists matching Docs.Doc on (path == route)
  }
}
source Docs from "**/*.md" {
  fact Doc match path:ident
}
"#;

        // Act.
        let err = compile_err(def);

        // Assert.
        assert!(err.contains("unknown join key 'route' on 'Docs.Doc'"), "got: {err}");
    }

    #[test]
    fn lower_cross_fact_plan_rejects_unknown_target_fact() {
        // Arrange.
        let def = r#"
source Routes from "**/*.api" {
  fact Route match path:ident {
    ok = exists matching Docs.Missing on (path)
  }
}
source Docs from "**/*.md" {
  fact Doc match path:ident
}
"#;

        // Act.
        let err = compile_err(def);

        // Assert.
        assert!(err.contains("unknown fact 'Docs.Missing'"), "got: {err}");
    }

    #[test]
    fn lower_source_rejects_cross_fact_expr_in_forbid_rule() {
        // Arrange.
        let def = r#"
source Routes from "**/*.api" {
  fact Route match path:ident
  warn BAD forbid path:ident where exists matching Routes.Route on (path) message "no"
}
"#;

        // Act.
        let err = compile_err(def);

        // Assert.
        assert!(err.contains("cross-fact expressions cannot be used in a 'forbid' rule"), "got: {err}");
    }

    #[test]
    fn lower_source_rejects_cross_fact_expr_in_group_rule() {
        // Arrange.
        let def = r#"
source Routes from "**/*.api" {
  fact Route match path:ident
}
warn BAD
  group Routes.Route by (path)
  where count(matching Routes.Route on (path)) > 0
  message "no"
"#;

        // Act.
        let err = compile_err(def);

        // Assert.
        assert!(err.contains("cross-fact expressions cannot be used in a 'group' rule"), "got: {err}");
    }

    #[test]
    fn lower_source_rejects_scoped_pattern_op_in_cross_fact_computed_field() {
        // Arrange.
        let def = r#"
source Routes from "**/*.api" {
  fact Route match path:ident body:braces {
    flag = exists matching Docs.Doc on (path) && (body contains "auth")
  }
}
source Docs from "**/*.md" {
  fact Doc match path:ident
}
"#;

        // Act.
        let err = compile_err(def);

        // Assert.
        assert!(err.contains("'contains' cannot be used"), "got: {err}");
    }
}
