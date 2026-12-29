// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Unit tests for derived facts and top-level query rules.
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
