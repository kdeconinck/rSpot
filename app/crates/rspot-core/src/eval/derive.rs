// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Evaluates top-level `derive` joins (inner and left outer) and cross-source `for each` query rules.
use std::collections::{BTreeMap, HashMap};

use super::cross_fact_cache::CrossFactCache;
use super::join::META_FIELDS;
use super::{EvalError, FactInstance};
use crate::{CrossFactCtx, DerivedJoinKind, DerivedRule, Diagnostic, EvalCtx, IgnoreRules, QueryRule, Value};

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
    let Some(left_all) = facts_by_source.get(&rule.left_source) else {
        return Vec::new();
    };
    let empty = Vec::new();
    let right_all = facts_by_source.get(&rule.right_source).unwrap_or(&empty);

    let mut right_index: HashMap<Vec<String>, Vec<&FactInstance>> = HashMap::new();
    let right_keys: Vec<&str> = rule.on.iter().map(|pair| pair.right.as_str()).collect();
    let left_keys: Vec<&str> = rule.on.iter().map(|pair| pair.left.as_str()).collect();

    for fact in right_all.iter().filter(|fact| fact.fact_name == rule.right_fact) {
        if let Some(key) = extract_key_values(fact, &right_keys, rule, errors) {
            right_index.entry(key).or_default().push(fact);
        }
    }

    let mut left_facts: Vec<&FactInstance> = left_all
        .iter()
        .filter(|fact| fact.fact_name == rule.left_fact)
        .collect();
    left_facts.sort_by(|a, b| {
        a.file_path
            .cmp(&b.file_path)
            .then_with(|| a.span.start.cmp(&b.span.start))
    });

    let mut produced = Vec::new();
    let cache = CrossFactCache::new();

    for left in left_facts {
        let Some(key) = extract_key_values(left, &left_keys, rule, errors) else {
            continue;
        };

        if let Some(matches) = right_index.get(&key) {
            for right in matches {
                if let Some(instance) = build_derived_instance(rule, left, Some(right), facts_by_source, &cache, errors)
                {
                    produced.push(instance);
                }
            }
        } else if rule.kind == DerivedJoinKind::Left
            && let Some(instance) = build_derived_instance(rule, left, None, facts_by_source, &cache, errors)
        {
            produced.push(instance);
        }
    }

    produced
}

fn build_derived_instance(
    rule: &DerivedRule,
    left: &FactInstance,
    right: Option<&FactInstance>,
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
    cache: &CrossFactCache,
    errors: &mut Vec<EvalError>,
) -> Option<FactInstance> {
    let mut fields = left.fields.clone();
    fields.insert(format!("{}.matched", rule.alias), Value::Bool(right.is_some()));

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
            let default = if matches!(name.as_str(), "line" | "end_line") {
                Value::Int(0)
            } else {
                Value::Str(String::new())
            };
            fields.insert(format!("{}.{name}", rule.alias), default);
        }
    }

    let mut eval_values = fields.clone();
    for meta in META_FIELDS {
        if let Some(val) = left.get(meta) {
            eval_values.insert(meta.to_string(), val);
        }
    }

    if let Some(filter) = &rule.filter {
        let empty_caps = BTreeMap::new();
        let ctx = EvalCtx {
            captures: &empty_caps,
            values: Some(&eval_values),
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
                    left.file_path.clone(),
                    left.span,
                    format!("{}.{}", rule.output_source, rule.output_fact),
                    message,
                ));
                return None;
            }
        }
    }

    for computed in &rule.computed {
        let empty_caps = BTreeMap::new();
        let ctx = EvalCtx {
            captures: &empty_caps,
            values: Some(&eval_values),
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
        match computed.expr.eval_with(ctx) {
            Ok(val) => {
                eval_values.insert(computed.name.clone(), val.clone());
                fields.insert(computed.name.clone(), val);
            }
            Err(message) => {
                errors.push(EvalError::for_subject(
                    left.file_path.clone(),
                    left.span,
                    format!("{}.{}", rule.output_source, rule.output_fact),
                    message,
                ));
                return None;
            }
        }
    }

    Some(FactInstance {
        fact_name: rule.output_fact.clone(),
        source_id: left.source_id,
        file_path: left.file_path.clone(),
        file_dir: left.file_dir.clone(),
        file_name: left.file_name.clone(),
        file_ext: left.file_ext.clone(),
        line: left.line,
        end_line: left.end_line,
        span: left.span,
        fields,
    })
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
                fact.file_path.clone(),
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
        Value::Str(text) => text,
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

    for rule in query_rules {
        let Some(all_facts) = facts_by_source.get(&rule.source) else {
            continue;
        };

        let mut facts: Vec<&FactInstance> = all_facts.iter().filter(|fact| fact.fact_name == rule.fact).collect();
        facts.sort_by(|a, b| {
            a.file_path
                .cmp(&b.file_path)
                .then_with(|| a.span.start.cmp(&b.span.start))
        });

        for fact in facts {
            let values = build_query_values(&rule.var, fact);

            if let Some(filter) = &rule.filter {
                let ctx = EvalCtx {
                    captures: &empty_caps,
                    values: Some(&values),
                    source: "",
                    ignore: IgnoreRules::default(),
                    patterns: &[],
                    cross_facts: Some(CrossFactCtx {
                        facts_by_source,
                        current_source: &rule.source,
                        current_fact: fact,
                        cache: &cache,
                    }),
                };
                match filter.try_matches_with(ctx) {
                    Ok(true) => {}
                    Ok(false) => continue,
                    Err(message) => {
                        errors.push(EvalError::for_rule(fact.file_path.clone(), fact.span, rule.id, message));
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

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(diagnostics)
}

fn build_query_values(var: &str, fact: &FactInstance) -> BTreeMap<String, Value> {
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
}
