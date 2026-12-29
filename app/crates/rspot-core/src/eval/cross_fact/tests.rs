// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Unit tests for cross-fact queries, plans, and deferred rules.
use std::collections::BTreeMap;

use super::{evaluate_cross_plan, evaluate_deferred_fact_rules};
use crate::{
    Diagnostic, Interner, SourceTable, Value, evaluate_queries, evaluate_unique, extract_facts, lower_cross_fact_plan,
    lower_derived_rules, lower_query_rules, lower_source, parse_definition_file,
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
        let fields = vec![(field.0.to_string(), Value::Str(field.1.to_string()))];

        crate::FactInstance {
            fact_name: name.to_string(),
            source_id: crate::SourceId(0),
            file_path: path.into(),
            file_dir: "".into(),
            file_name: path.into(),
            file_ext: "txt".into(),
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
    let calls: Vec<_> = facts["Code"].iter().filter(|fact| fact.fact_name == "Call").collect();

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
    let item = out.facts["Code"].iter().find(|fact| fact.fact_name == "Item").unwrap();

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
fn evaluate_cross_plan_with_liveness_moves_dead_union_inputs() {
    // Arrange.
    let def = r#"
source Code from "**/*.txt" {
  fact One match "a" name:ident
  fact Two match "b" name:ident
}
derive Code.All from Code.One union Code.Two
"#;
    let parsed = crate::parse_definition_file(def).unwrap();
    let mut interner = crate::Interner::new();
    let plans: Vec<_> = parsed
        .all_sources()
        .map(|src| crate::lower_source(src, &mut interner).unwrap())
        .collect();
    let derives = crate::lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
    let cross_plan = crate::lower_cross_fact_plan(&plans, &derives, &interner).unwrap();
    let mut table = crate::SourceTable::new();
    let id = table.add("f.txt", "a x b y");
    let mut facts = BTreeMap::from([(
        "Code".to_string(),
        crate::extract_facts(&plans[0], table.get(id)).unwrap(),
    )]);
    let live = std::collections::HashSet::new();

    // Act.
    super::evaluate_cross_plan_with_liveness(&cross_plan, &plans, &derives, &mut facts, &live).unwrap();
    let names: Vec<&str> = facts["Code"].iter().map(|fact| fact.fact_name.as_str()).collect();

    // Assert.
    assert_eq!(names, vec!["All", "All"]);
}

#[test]
fn evaluate_cross_plan_with_liveness_preserves_live_union_inputs() {
    // Arrange.
    let def = r#"
source Code from "**/*.txt" {
  fact One match "a" name:ident
  fact Two match "b" name:ident
}
derive Code.All from Code.One union Code.Two
"#;
    let parsed = crate::parse_definition_file(def).unwrap();
    let mut interner = crate::Interner::new();
    let plans: Vec<_> = parsed
        .all_sources()
        .map(|src| crate::lower_source(src, &mut interner).unwrap())
        .collect();

    let derives = crate::lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
    let cross_plan = crate::lower_cross_fact_plan(&plans, &derives, &interner).unwrap();
    let mut table = crate::SourceTable::new();
    let id = table.add("f.txt", "a x b y");
    let mut facts = BTreeMap::from([(
        "Code".to_string(),
        crate::extract_facts(&plans[0], table.get(id)).unwrap(),
    )]);
    let live = std::collections::HashSet::from([("Code".to_string(), "One".to_string())]);

    // Act.
    super::evaluate_cross_plan_with_liveness(&cross_plan, &plans, &derives, &mut facts, &live).unwrap();
    let names: Vec<&str> = facts["Code"].iter().map(|fact| fact.fact_name.as_str()).collect();

    // Assert.
    assert_eq!(names, vec!["One", "Two", "All", "All"]);
}

#[test]
fn evaluate_cross_plan_lookup_matching_picks_first_sorted_and_excludes_self() {
    // Arrange.
    let def = r#"
source Items from "**/*.txt" {
  fact Item match name:ident val:ident {
    other = lookup(matching Items.Item on (name), val)
  }
}
"#;

    // Act.
    let out = run_suite(
        def,
        &[("b.txt", "k from_b"), ("a.txt", "k from_a"), ("c.txt", "k from_c")],
    );
    let items = &out.facts["Items"];
    let by_file = |path: &str| {
        items
            .iter()
            .find(|fact| &*fact.file_path == path)
            .and_then(|fact| fact.get("other"))
    };

    // Assert.
    assert_eq!(
        (by_file("a.txt"), by_file("b.txt"), by_file("c.txt")),
        (
            Some(Value::Str("from_b".to_string())),
            Some(Value::Str("from_a".to_string())),
            Some(Value::Str("from_a".to_string())),
        )
    );
}

#[test]
fn evaluate_cross_plan_lookup_matching_skips_target_missing_right_key_field() {
    // Arrange.
    let def = r#"
source Routes from "**/*.api" {
  fact Route match key:ident {
    found = exists matching Docs.Doc on (key)
  }
}
source Docs from "**/*.md" {
  fact Doc match key:ident
}
"#;
    let parsed = crate::parse_definition_file(def).unwrap();
    let mut interner = crate::Interner::new();
    let plans: Vec<_> = parsed
        .all_sources()
        .map(|src| crate::lower_source(src, &mut interner).unwrap())
        .collect();
    let derives = crate::lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
    let cross_plan = crate::lower_cross_fact_plan(&plans, &derives, &interner).unwrap();

    let route = crate::FactInstance {
        fact_name: "Route".to_string(),
        source_id: crate::SourceId(0),
        file_path: "r.api".into(),
        file_dir: "".into(),
        file_name: "r.api".into(),
        file_ext: "api".into(),
        line: 1,
        end_line: 1,
        span: crate::Span::new(0, 1),
        fields: vec![("key".to_string(), Value::Str("a".to_string()))],
    };
    let incomplete_doc = crate::FactInstance {
        fact_name: "Doc".to_string(),
        source_id: crate::SourceId(1),
        file_path: "d.md".into(),
        file_dir: "".into(),
        file_name: "d.md".into(),
        file_ext: "md".into(),
        line: 1,
        end_line: 1,
        span: crate::Span::new(0, 1),
        fields: Vec::new(),
    };
    let mut facts = BTreeMap::from([
        ("Routes".to_string(), vec![route]),
        ("Docs".to_string(), vec![incomplete_doc]),
    ]);

    // Act.
    evaluate_cross_plan(&cross_plan, &plans, &derives, &mut facts).unwrap();

    // Assert.
    assert_eq!(facts["Routes"][0].get("found"), Some(Value::Bool(false)));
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
    assert!(
        err.contains("cyclic cross-fact computed field dependency"),
        "got: {err}"
    );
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
    assert!(
        err.contains("cross-fact expressions cannot be used in a 'forbid' rule"),
        "got: {err}"
    );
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
    assert!(
        err.contains("cross-fact expressions cannot be used in a 'group' rule"),
        "got: {err}"
    );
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

fn run_suite_err(definition: &str, files: &[(&str, &str)]) -> String {
    let parsed = parse_definition_file(definition).unwrap();
    let mut interner = Interner::new();
    let plans: Vec<_> = parsed
        .all_sources()
        .map(|src| lower_source(src, &mut interner).unwrap())
        .collect();

    let derives = lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
    let cross_plan = lower_cross_fact_plan(&plans, &derives, &interner).unwrap();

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

    let errs = evaluate_cross_plan(&cross_plan, &plans, &derives, &mut facts).unwrap_err();

    errs[0].message.clone()
}

#[test]
fn evaluate_concat_joins_computed_and_literal_strings() {
    // Arrange.
    let def = r#"
source Api from "**/*.api" {
  fact Route match prefix:ident path:ident {
    full = prefix + "/" + path
  }
}
"#;

    // Act.
    let res = run_suite(def, &[("a.api", "v1 tags")]);

    // Assert.
    assert_eq!(res.facts["Api"][0].get("full"), Some(Value::Str("v1/tags".to_string())));
}

#[test]
fn evaluate_concat_works_in_for_each_comparison() {
    // Arrange.
    let def = r#"
source Api from "**/*.api" {
  fact Route match prefix:ident path:ident
}
warn HIT
  for each r in Api.Route
  where r.prefix + "/" + r.path == "v1/tags"
  message "hit"
"#;

    // Act.
    let res = run_suite(def, &[("a.api", "v1 tags")]);

    // Assert.
    assert_eq!(res.diagnostics.len(), 1);
}

#[test]
fn evaluate_format_renders_placeholders_and_method_calls() {
    // Arrange.
    let def = r#"
source Api from "**/*.api" {
  fact Route match prefix:ident path:str {
    full = format("{prefix}/{path.unquote().lower()}")
  }
}
"#;

    // Act.
    let res = run_suite(def, &[("a.api", "v1 \"Tags\"")]);

    // Assert.
    assert_eq!(res.facts["Api"][0].get("full"), Some(Value::Str("v1/tags".to_string())));
}

#[test]
fn evaluate_format_preserves_escaped_braces() {
    // Arrange.
    let def = r#"
source Api from "**/*.api" {
  fact Route match prefix:ident param:ident {
    full = format("/{prefix}/{{{param}}}")
  }
}
"#;

    // Act.
    let res = run_suite(def, &[("a.api", "tags tagId")]);

    // Assert.
    assert_eq!(
        res.facts["Api"][0].get("full"),
        Some(Value::Str("/tags/{tagId}".to_string()))
    );
}

#[test]
fn evaluate_format_leaves_plain_string_braces_literal() {
    // Arrange.
    let def = r#"
source Api from "**/*.api" {
  fact Route match prefix:ident {
    pattern = "{resourceType}/{resourceId}/versions"
  }
}
"#;

    // Act.
    let res = run_suite(def, &[("a.api", "tags")]);

    // Assert.
    assert_eq!(
        res.facts["Api"][0].get("pattern"),
        Some(Value::Str("{resourceType}/{resourceId}/versions".to_string()))
    );
}

#[test]
fn evaluate_format_orders_deferred_computed_field_dependency() {
    // Arrange.
    let def = r#"
source Code from "**/*.cs" {
  fact Constant match name:ident "=" raw:str {
    value = raw.unquote()
  }
  fact Route match prefix:ident path:str {
    resolved = resolve(path.unquote(), matching Code.Constant on (name), value)
    full = format("/{prefix}/{resolved}")
  }
}
"#;
    let files = [("a.cs", "Seg = \"tags\"\nv1 \"{Seg}\"")];

    // Act.
    let res = run_suite(def, &files);
    let route = res.facts["Code"].iter().find(|f| f.fact_name == "Route").unwrap();

    // Assert.
    assert_eq!(route.get("full"), Some(Value::Str("/v1/tags".to_string())));
}

#[test]
fn lower_source_format_rejects_unknown_placeholder() {
    // Arrange.
    let def = r#"
source Api from "**/*.api" {
  fact Route match prefix:ident {
    full = format("{missing}")
  }
}
"#;

    // Act.
    let err = compile_err(def);

    // Assert.
    assert!(err.contains("unknown placeholder '{missing}'"), "got: {err}");
}

#[test]
fn evaluate_resolve_expands_escaped_and_interpolated_csharp_route() {
    // Arrange.
    let def = r#"
source Code from "**/*.txt" {
  token dotted = ('a'..'z' | 'A'..'Z' | '0'..'9' | '_' | '.')+
  fact Constant match "const" name:dotted "=" raw:str {
    value = raw.unquote()
  }
  fact Route match "route" path:str {
    resolved = resolve(path.unquote(), matching Code.Constant on (name), value)
  }
}
"#;
    let input = concat!(
        "const TagsRoutingModule.ResourcePathSegment = \"tags\"\n",
        "const tagIdRouteParameter = \"tagId\"\n",
        "route \"/{TagsRoutingModule.ResourcePathSegment}/{{{tagIdRouteParameter}}}\"\n",
    );

    // Act.
    let res = run_suite(def, &[("routes.txt", input)]);
    let route = res.facts["Code"].iter().find(|f| f.fact_name == "Route").unwrap();

    // Assert.
    assert_eq!(route.get("resolved"), Some(Value::Str("/tags/{tagId}".to_string())));
}

#[test]
fn evaluate_resolve_expands_nested_constants_and_keeps_unknown_holes() {
    // Arrange.
    let def = r#"
source Code from "**/*.txt" {
  fact Constant match "const" name:ident "=" raw:str {
    value = raw.unquote()
  }
  fact Route match "route" path:str {
    resolved = resolve(path.unquote(), matching Code.Constant on (name), value)
  }
}
"#;
    let input = concat!(
        "const ResourcePathSegment = \"tags\"\n",
        "const versionRoute = \"{ResourcePathSegment}/{resourceType}/{resourceId}/versions\"\n",
        "route \"/{versionRoute}\"\n",
    );

    // Act.
    let res = run_suite(def, &[("routes.txt", input)]);
    let route = res.facts["Code"].iter().find(|f| f.fact_name == "Route").unwrap();

    // Assert.
    assert_eq!(
        route.get("resolved"),
        Some(Value::Str("/tags/{resourceType}/{resourceId}/versions".to_string()))
    );
}

#[test]
fn evaluate_resolve_allows_repeated_and_diamond_references() {
    // Arrange.
    let def = r#"
source Code from "**/*.txt" {
  fact Constant match "const" name:ident "=" raw:str {
    value = raw.unquote()
  }
  fact Route match "route" path:str {
    resolved = resolve(path.unquote(), matching Code.Constant on (name), value)
  }
}
"#;
    let input = "const a = \"x\"\nconst b = \"{a}/y\"\nroute \"/{a}/{b}\"\n";

    // Act.
    let res = run_suite(def, &[("routes.txt", input)]);
    let route = res.facts["Code"].iter().find(|f| f.fact_name == "Route").unwrap();

    // Assert.
    assert_eq!(route.get("resolved"), Some(Value::Str("/x/x/y".to_string())));
}

#[test]
fn evaluate_resolve_supports_custom_delimiters() {
    // Arrange.
    let def = r#"
source Vars from "**/*.txt" {
  fact Var match "var" name:ident "=" raw:str {
    value = raw.unquote()
  }
  fact Path match "path" raw:str {
    resolved = resolve(raw.unquote(), matching Vars.Var on (name), value, "${", "}")
  }
}
"#;
    let input = "var base = \"api\"\npath \"/${base}/${${lit}}\"\n";

    // Act.
    let res = run_suite(def, &[("vars.txt", input)]);
    let path = res.facts["Vars"].iter().find(|f| f.fact_name == "Path").unwrap();

    // Assert.
    assert_eq!(path.get("resolved"), Some(Value::Str("/api/${lit}".to_string())));
}

#[test]
fn evaluate_resolve_detects_cyclic_reference() {
    // Arrange.
    let def = r#"
source Code from "**/*.txt" {
  fact Constant match "const" name:ident "=" raw:str {
    value = raw.unquote()
  }
  fact Route match "route" path:str {
    resolved = resolve(path.unquote(), matching Code.Constant on (name), value)
  }
}
"#;
    let input = "const a = \"{b}\"\nconst b = \"{a}\"\nroute \"{a}\"\n";

    // Act.
    let err = run_suite_err(def, &[("cycle.txt", input)]);

    // Assert.
    assert!(err.contains("cyclic resolve dependency involving 'a'"), "got: {err}");
}

#[test]
fn evaluate_resolve_enforces_max_depth() {
    // Arrange.
    let def = r#"
source Code from "**/*.txt" {
  fact Constant match "const" name:ident "=" raw:str {
    value = raw.unquote()
  }
  fact Route match "route" path:str {
    resolved = resolve(path.unquote(), matching Code.Constant on (name), value)
  }
}
"#;
    let mut input = String::new();
    for idx in 0..18 {
        input.push_str(&format!("const c{idx} = \"{{c{}}}\"\n", idx + 1));
    }
    input.push_str("const c18 = \"end\"\nroute \"{c0}\"\n");

    // Act.
    let err = run_suite_err(def, &[("deep.txt", &input)]);

    // Assert.
    assert!(err.contains("exceeded maximum depth of 16"), "got: {err}");
}

#[test]
fn evaluate_resolve_excludes_self_when_targeting_same_fact() {
    // Arrange.
    let def = r#"
source Code from "**/*.txt" {
  fact Constant match "const" name:ident "=" raw:str {
    value = raw.unquote()
    resolved = resolve(raw.unquote(), matching Code.Constant on (name), value)
  }
}
"#;

    // Act.
    let res = run_suite(def, &[("self.txt", "const a = \"{a}\"\n")]);

    // Assert.
    assert_eq!(
        res.facts["Code"][0].get("resolved"),
        Some(Value::Str("{a}".to_string()))
    );
}

#[test]
fn evaluate_resolve_same_kind_duplicate_keys_excludes_only_self() {
    // Arrange.
    let def = r#"
source Code from "**/*.txt" {
  fact Constant match "const" name:ident "=" raw:str "ref" target:str {
    value = raw.unquote()
    resolved = resolve(target.unquote(), matching Code.Constant on (name), value)
  }
}
"#;

    // Act.
    let res = run_suite(
        def,
        &[
            ("b.txt", "const a = \"second\" ref \"{a}\"\n"),
            ("a.txt", "const a = \"first\" ref \"{a}\"\n"),
        ],
    );
    let by_file = |path: &str| {
        res.facts["Code"]
            .iter()
            .find(|fact| &*fact.file_path == path)
            .and_then(|fact| fact.get("resolved"))
    };

    // Assert.
    assert_eq!(
        (by_file("a.txt"), by_file("b.txt")),
        (
            Some(Value::Str("second".to_string())),
            Some(Value::Str("first".to_string())),
        )
    );
}

#[test]
fn evaluate_resolve_and_format_compose_in_policy_match_derive() {
    // Arrange.
    let def = r#"
source Code from "**/*.txt" {
  fact Constant match "const" name:ident "=" raw:str {
    value = raw.unquote()
  }
  fact Route match "route" verb:ident group:ident path:str {
    resolved = resolve(path.unquote(), matching Code.Constant on (name), value)
    full = format("/{group}{resolved}")
  }
}
source Policy from "**/*.rego" {
  fact Rule match "allow" verb:ident pat:str {
    p = pat.unquote()
  }
}
derive Check.Hit from Code.Route join Policy.Rule as r on (verb) where full.matches(r.p)
"#;
    let files = [
        ("r.txt", "const seg = \"tags\"\nroute get api \"/{seg}/{{{id}}}\"\n"),
        ("p.rego", "allow get \"/api/tags/*\"\n"),
    ];

    // Act.
    let res = run_suite(def, &files);

    // Assert.
    assert_eq!(res.facts["Check"].len(), 1);
}

#[test]
fn lower_source_rejects_empty_resolve_delimiter() {
    // Arrange.
    let def = r#"
source Code from "**/*.txt" {
  fact Constant match name:ident v:str
  fact Route match path:str {
    out = resolve(path, matching Code.Constant on (name), v, "", "}")
  }
}
"#;

    // Act.
    let err = compile_err(def);

    // Assert.
    assert!(err.contains("resolve requires a non-empty delimiter"), "got: {err}");
}

#[test]
fn lower_source_rejects_unknown_resolve_key_field() {
    // Arrange.
    let def = r#"
source Code from "**/*.txt" {
  fact Constant match name:ident v:str
  fact Route match path:str {
    out = resolve(path, matching Code.Constant on (missing), v)
  }
}
"#;

    // Act.
    let err = compile_err(def);

    // Assert.
    assert!(err.contains("unknown join key 'missing'"), "got: {err}");
}

#[test]
fn lower_source_rejects_unknown_resolve_value_field() {
    // Arrange.
    let def = r#"
source Code from "**/*.txt" {
  fact Constant match name:ident v:str
  fact Route match path:str {
    out = resolve(path, matching Code.Constant on (name), missing)
  }
}
"#;

    // Act.
    let err = compile_err(def);

    // Assert.
    assert!(err.contains("unknown field 'missing'"), "got: {err}");
}

#[test]
fn lower_source_rejects_resolve_in_forbid_rule() {
    // Arrange.
    let def = r#"
source Code from "**/*.txt" {
  fact Constant match name:ident v:str
  warn BAD
    forbid path:str
    where resolve(path, matching Code.Constant on (name), v) == "x"
    message "no"
}
"#;

    // Act.
    let err = compile_err(def);

    // Assert.
    assert!(
        err.contains("cross-fact expressions cannot be used in a 'forbid' rule"),
        "got: {err}"
    );
}

#[test]
fn lower_source_rejects_resolve_in_group_rule() {
    // Arrange.
    let def = r#"
source Code from "**/*.txt" {
  fact Constant match name:ident v:str
}
warn BAD
  group Code.Constant by (name)
  where resolve(name, matching Code.Constant on (name), v) == "x"
  message "no"
"#;

    // Act.
    let err = compile_err(def);

    // Assert.
    assert!(
        err.contains("cross-fact expressions cannot be used in a 'group' rule"),
        "got: {err}"
    );
}

#[test]
fn lower_source_rejects_cyclic_deferred_resolve_dependency() {
    // Arrange.
    let def = r#"
source Code from "**/*.txt" {
  fact Constant match name:ident raw:str {
    value = resolve(raw, matching Code.Constant on (name), value)
  }
}
"#;

    // Act.
    let err = compile_err(def);

    // Assert.
    assert!(
        err.contains("cyclic cross-fact computed field dependency"),
        "got: {err}"
    );
}

#[test]
fn evaluate_cross_plan_sum_matching_totals_across_sources_and_defaults_to_zero() {
    // Arrange.
    let def = r#"
source Pools from "**/*.pool" {
  fact Pool match "pool" name:ident {
    total = sum(matching Routing.Backend on (name == pool), weight)
  }
}
source Routing from "**/*.cfg" {
  fact Backend match "backend" pool:ident weight:int
}
"#;

    // Act.
    let out = run_suite(
        def,
        &[
            ("pools.pool", "pool api\npool empty"),
            ("backends.cfg", "backend api 60\nbackend api 40"),
        ],
    );
    let pools = &out.facts["Pools"];

    // Assert.
    assert_eq!(
        (pools[0].get("total"), pools[1].get("total")),
        (Some(Value::Int(100)), Some(Value::Int(0)))
    );
}

#[test]
fn evaluate_cross_plan_sum_same_fact_excludes_current_fact() {
    // Arrange.
    let def = r#"
source Routing from "**/*.cfg" {
  fact Backend match "backend" pool:ident weight:int {
    other_weight = sum(matching Routing.Backend on (pool), weight)
  }
}
"#;

    // Act.
    let out = run_suite(def, &[("a.cfg", "backend api 30\nbackend api 70\nbackend web 50")]);
    let backends = &out.facts["Routing"];

    // Assert.
    assert_eq!(
        (
            backends[0].get("other_weight"),
            backends[1].get("other_weight"),
            backends[2].get("other_weight"),
        ),
        (Some(Value::Int(70)), Some(Value::Int(30)), Some(Value::Int(0)))
    );
}

#[test]
fn evaluate_cross_plan_sum_rejects_non_integer_and_overflow() {
    // Arrange.
    let bad_def = r#"
source Pools from "**/*.pool" {
  fact Pool match "pool" name:ident {
    total = sum(matching Routing.Backend on (name == pool), weight)
  }
}
source Routing from "**/*.cfg" {
  fact Backend match "backend" pool:ident weight:ident
}
"#;
    let parsed = parse_definition_file(bad_def).unwrap();
    let mut interner = Interner::new();
    let plans: Vec<_> = parsed
        .all_sources()
        .map(|src| lower_source(src, &mut interner).unwrap())
        .collect();

    let derives = lower_derived_rules(&parsed.derive_rules, &plans, &interner).unwrap();
    let cross_plan = lower_cross_fact_plan(&plans, &derives, &interner).unwrap();
    let mut sources = SourceTable::new();
    let p = sources.add("pools.pool", "pool api");
    let b = sources.add("backends.cfg", "backend api abc");
    let mut facts = BTreeMap::from([
        ("Pools".to_string(), extract_facts(&plans[0], sources.get(p)).unwrap()),
        ("Routing".to_string(), extract_facts(&plans[1], sources.get(b)).unwrap()),
    ]);

    // Act.
    let errors = evaluate_cross_plan(&cross_plan, &plans, &derives, &mut facts).unwrap_err();

    // Assert.
    assert_eq!(errors.len(), 1);
    assert!(errors[0].message.contains("must be an integer for sum"));
    assert!(errors[0].message.contains("backends.cfg@line 1"));
}

#[test]
fn evaluate_cross_plan_sum_overflow_returns_eval_error() {
    // Arrange.
    let def = r#"
source Pools from "**/*.pool" {
  fact Pool match "pool" name:ident {
    total = sum(matching Routing.Backend on (name == pool), weight)
  }
}
source Routing from "**/*.cfg" {
  fact Backend match "backend" pool:ident weight:int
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
    let mut sources = SourceTable::new();
    let p = sources.add("pools.pool", "pool api");
    let b = sources.add("backends.cfg", "backend api 9223372036854775807\nbackend api 1");
    let mut facts = BTreeMap::from([
        ("Pools".to_string(), extract_facts(&plans[0], sources.get(p)).unwrap()),
        ("Routing".to_string(), extract_facts(&plans[1], sources.get(b)).unwrap()),
    ]);

    // Act.
    let errors = evaluate_cross_plan(&cross_plan, &plans, &derives, &mut facts).unwrap_err();

    // Assert.
    assert_eq!(errors.len(), 1);
    assert!(errors[0].message.contains("integer overflow"));
}

#[test]
fn lower_source_rejects_group_sum_outside_group_rule() {
    // Arrange.
    let def = r#"
source Routing from "**/*.cfg" {
  fact Backend match "backend" weight:int
  warn BAD for each b in Backend where sum(weight) > 0 message "bad"
}
"#;

    // Act.
    let err = compile_err(def);

    // Assert.
    assert!(err.contains("group 'sum(field)' can only be used in a 'group' rule"));
}

#[test]
fn evaluate_cross_plan_unmatched_lookup_defaults_start_and_end_to_zero() {
    // Arrange.
    let def = r#"
source A from "**/*.a" {
  fact Item match "item" id:ident {
    other_start = lookup(matching B.Other on (id), start)
    other_end = lookup(matching B.Other on (id), end)
  }
}

source B from "**/*.b" {
  fact Other match "other" id:ident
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
    let mut sources = SourceTable::new();
    let a = sources.add("a.a", "item one");
    let mut facts = BTreeMap::from([
        ("A".to_string(), extract_facts(&plans[0], sources.get(a)).unwrap()),
        ("B".to_string(), Vec::new()),
    ]);

    // Act.
    evaluate_cross_plan(&cross_plan, &plans, &derives, &mut facts).unwrap();

    // Assert.
    let item = &facts["A"][0];
    assert_eq!(item.get("other_start"), Some(Value::Int(0)));
    assert_eq!(item.get("other_end"), Some(Value::Int(0)));
}

#[test]
fn evaluate_cross_plan_lookup_preserves_int_capture_type_and_raw_text() {
    // Arrange.
    let def = r#"
source A from "**/*.a" {
  fact Ref match "ref" id:ident {
    looked_up = lookup(matching B.Target on (id), num)
    plus_three = looked_up + 3
  }
}

source B from "**/*.b" {
  fact Target match "target" id:ident num:int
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
    let mut sources = SourceTable::new();
    let a = sources.add("a.a", "ref x");
    let b = sources.add("b.b", "target x 007");
    let mut facts = BTreeMap::from([
        ("A".to_string(), extract_facts(&plans[0], sources.get(a)).unwrap()),
        ("B".to_string(), extract_facts(&plans[1], sources.get(b)).unwrap()),
    ]);

    // Act.
    evaluate_cross_plan(&cross_plan, &plans, &derives, &mut facts).unwrap();

    // Assert.
    let item = &facts["A"][0];
    assert_eq!(item.get("looked_up"), Some(Value::IntText("007".to_string())));
    assert_eq!(item.get("plus_three"), Some(Value::Int(10)));
}
