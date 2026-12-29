// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! End-to-end characterization tests covering all `rspot-wasm` report models and edge paths.
use rspot_wasm::execute;

const FULL_SUITE: &str = r#"
define is_bad(x) = x == "bad"

source S from "*.s" {
  ignore comments "//", "/*".."*/"
  ignore strings "\"", "`", "{".."}" except "$\"".."{"
  fact Item match "item" name:ident val:int {
    ext = count(matching T.Cfg on (name))
  }
  fact Extra match "extra" name:ident
  error DUP_ITEM unique Item by (name) message "dup {name}" why "Keep unique."
  info BAD_PAT
    forbid "bad" ... "end" target:ident
    where is_bad(target)
    report target
    message "bad {target}"
    why "Avoid bad."
  warn FACT_RULE
    for each i in Item
    where i.ext == 0
    message "no cfg {i.name}"
    why "Add cfg."
}

source T from "*.t" {
  fact Cfg match "cfg" name:ident
  fact Other match "other" name:ident
}

derive D.Inner from S.Item
  join T.Cfg as c on (name == name)
  where name != "skip"

derive D.Left from S.Item
  left join T.Cfg as c on (name == name)

derive D.Union from S.Item union S.Item

derive D.Trans from S.Item
  transitive on (name == name) as end max depth 2

error NEED_CFG
  require S.Item matching T.Cfg on (name)
  unless name == "sys"
  unless matching T.Other on (name)
  message "need {name}"
  why "Configure it."

error FORBID_POS
  forbid S.Item before T.Cfg
  unless same line as S.Extra
  message "pos"

error J_WITHIN forbid S.Item within T.Cfg message "w"
error J_AFTER forbid S.Item after T.Cfg message "a"
error J_SAME forbid S.Item same line as T.Cfg message "sl"
error J_ADJ forbid S.Item adjacent to T.Cfg message "adj"

error G_RULE
  group S.Item by (name)
  where count() > 1 || count(T.Cfg) == 0
  message "grp {name}"
  why "Check group."

error Q_RULE
  for each r in D.Inner
  where r.c.matched
  message "q {r.name}"
  why "Check query."

error NEED_ANY
  require any T.Cfg
  message "need any cfg"
  why "Add at least one."

test "Pass test" on S """
  item ok 1
""" expect none

test "Fail test" on S """
  item ok 1
""" expect BAD_PAT at 1
"#;

#[test]
fn plan_serializes_all_rule_kinds_cross_steps_and_metadata() {
    // Act.
    let resp = execute("plan", FULL_SUITE, &[]);

    // Assert.
    assert!(resp.starts_with(r#"{"ok":true,"result":"#), "{resp}");
    assert!(
        resp.contains(r#""kind":"computed""#)
            && resp.contains(r#""kind":"derive""#)
            && resp.contains("max depth 2")
            && resp.contains("union S.Item")
            && resp.contains("left join")
            && resp.contains("Joins matching facts")
            && resp.contains(r#""uniqueRules":[{"ruleId":"DUP_ITEM""#)
            && resp.contains(r#""relation":"within""#)
            && resp.contains(r#""relation":"before""#)
            && resp.contains(r#""relation":"after""#)
            && resp.contains(r#""relation":"same line as""#)
            && resp.contains(r#""relation":"adjacent to""#)
            && resp.contains("unless condition holds")
            && resp.contains("unless same line as S.Extra")
            && resp.contains(r#""groups":[{"ruleId":"G_RULE""#)
            && resp.contains(r#""queries":[{"ruleId":"Q_RULE""#)
            && resp.contains(r#""requireAny":[{"ruleId":"NEED_ANY""#)
            && resp.contains(r#""kind":"forbid""#)
            && resp.contains(r#""kind":"for each""#)
            && resp.contains(r#""comments":["//","/*...*/"]"#)
            && resp.contains(r#""strings":["\"","`","{...}"]"#)
    );
}

#[test]
fn tokenize_parse_and_inspect_return_detailed_streams_traces_and_facts() {
    // Arrange.
    let files = [("a.s", "item alpha 1\nbad 1 end ok\n// hi\n\"str\" $\"x{bad}\"\n")];

    // Act.
    let tok = execute("tokenize", FULL_SUITE, &files);
    let parsed = execute("parse", FULL_SUITE, &files);
    let inspected = execute("inspect", FULL_SUITE, &files);

    // Assert.
    assert!(tok.contains(r#""kind":"comment""#), "tok: {tok}");
    assert!(tok.contains(r#""kind":"string""#), "tok: {tok}");
    assert!(tok.contains(r#""definitions":[{"#), "tok: {tok}");
    assert!(parsed.contains(r#""kind":"skip""#), "parsed: {parsed}");
    assert!(parsed.contains(r#""reportCapture":"target""#), "parsed: {parsed}");
    assert!(
        parsed.contains(r#""factMatches":[{"factName":"Item""#),
        "parsed: {parsed}"
    );

    assert!(inspected.contains(r#""name":"Item""#), "inspected: {inspected}");
}

#[test]
fn inspect_all_returns_facts_unique_groups_and_joins_with_exemptions() {
    // Arrange.
    let files = [
        ("a.s", "item dup 1\nitem dup 2\nitem sys 3\nextra e\n"),
        ("a.t", "cfg ok\n"),
    ];

    // Act.
    let resp = execute("inspectAll", FULL_SUITE, &files);

    // Assert.
    assert!(resp.contains(r#""unique":[{"ruleId":"DUP_ITEM""#), "resp: {resp}");
    assert!(resp.contains(r#""duplicates":[{"name":"Item""#), "resp: {resp}");
    assert!(resp.contains(r#""groups":[{"ruleId":"G_RULE""#), "resp: {resp}");
    assert!(
        resp.contains(r#""secondaryCounts":[{"target":"count(T.Cfg)""#),
        "resp: {resp}"
    );

    assert!(
        resp.contains(r#""exemptedBy":"unless condition holds""#),
        "resp: {resp}"
    );
}

#[test]
fn test_operation_reports_both_passing_and_failing_outcomes() {
    // Act.
    let resp = execute("test", FULL_SUITE, &[]);

    // Assert.
    assert!(
        resp.contains(r#"{"name":"Pass test","passed":true,"failure":null}"#)
            && resp.contains(r#"{"name":"Fail test","passed":false,"failure":"Expected 'BAD_PAT' at line 1"#)
    );
}

#[test]
fn analyze_and_suppressed_cover_unlocated_diagnostics_and_json_escaping() {
    // Arrange.
    let def = r#"
source S from "*.s" {
  ignore comments "//"
  fact Item match "item" name:ident {
    has_ok = true
    num = 42
  }
  warn ESC forbid "hit" message "quote \" backslash \\ ctrl \n \t"
}
source T from "*.t" {
  fact Cfg match "cfg" name:ident
}
error NEED_CFG require any T.Cfg message "missing cfg"
"#;
    let files = [("a.s", "item a\nhit\nhit // spot:ignore ESC\n")];

    // Act.
    let analyzed = execute("analyze", def, &files);
    let suppressed = execute("suppressed", def, &files);

    // Assert.
    assert!(
        analyzed.contains(r#""ruleId":"NEED_CFG","severity":"error","path":null,"span":null"#)
            && analyzed.contains(r#"quote \" backslash \\ ctrl \u000a \u0009"#)
            && suppressed.contains(r#""reason":null"#)
    );
}

#[test]
fn evaluation_errors_return_structured_error_envelopes_across_operations() {
    // Arrange.
    let def = r#"
source S from "*.s" {
  fact Item match "item" v:ident {
    total = sum(matching S.Item on (v), v)
  }
  warn BAD_CMP forbid "num" v:ident where v > 5 message "m"
}
"#;
    let files = [("a.s", "item abc\nitem abc\nnum xyz")];

    // Act.
    let analyze = execute("analyze", def, &files);
    let inspect_all = execute("inspectAll", def, &files);
    let parse = execute("parse", def, &files);

    // Assert.
    assert!(
        analyze.contains(r#""kind":"evaluation""#)
            && inspect_all.contains(r#""kind":"evaluation""#)
            && parse.contains(r#""kind":"evaluation""#)
    );
}

#[test]
fn definitions_and_engine_lowering_errors_report_originating_paths() {
    // Arrange.
    use rspot_wasm::{DefinitionProject, execute_project};
    let bad_path_proj = DefinitionProject {
        entry: "main.rspot",
        files: &[("a:b.rspot", "")],
    };

    let empty_path_proj = DefinitionProject {
        entry: "main.rspot",
        files: &[("./", "")],
    };

    let cases = [
        ("files A = \"*.a\"\nfiles A = \"*.b\"", "duplicate file set 'A'"),
        (
            "source S from Missing { warn R forbid \"x\" message \"m\" }",
            "unknown file set 'Missing'",
        ),
        (
            "source S from \"*.s\" { fact A match \"a\" k:ident }\n\
             error J require S.A matching S.Missing on (k) message \"m\"",
            "unknown fact",
        ),
        (
            "source S from \"*.s\" { fact A match \"a\" k:ident }\n\
             error G group S.Missing by (k) where count() > 0 message \"m\"",
            "unknown fact",
        ),
        (
            "source S from \"*.s\" { fact A match \"a\" k:ident }\n\
             error Q for each r in S.Missing message \"m\"",
            "unknown fact",
        ),
        (
            "source S from \"*.s\" { fact A match \"a\" k:ident }\n\
             error N require any S.Missing message \"m\"",
            "unknown fact",
        ),
    ];

    // Act.
    let bad_path = execute_project("analyze", &bad_path_proj, &[]);
    let empty_path = execute_project("analyze", &empty_path_proj, &[]);
    let lowering_ok = cases
        .iter()
        .all(|(def, expected)| execute("analyze", def, &[]).contains(expected));

    // Assert.
    assert!(
        bad_path.contains("Invalid definition path") && empty_path.contains("Invalid definition path") && lowering_ok
    );
}

#[test]
fn plan_and_parse_cover_tags_excludes_null_fields_and_deferred_fact_rules() {
    // Arrange.
    let def = r#"
files App = "*.s" excluding "skip/*"
source S from App {
  fact Item match "item" name:ident val:int {
    ext = count(matching S.Item on (name))
  }
  error DUP unique Item by (name) excluding "skip/*" message "dup" tags "t1"
  warn UNFILTERED forbid "raw" excluding "skip/*" message "raw" tags "t2"
  warn FACT_PLAIN for each i in Item excluding "skip/*" message "f {i.name}" tags "t3"
  warn FACT_DEFERRED for each i in Item where i.ext > 0 message "d {i.name}"
}
error J require S.Item matching S.Item on (name) message "j" tags "t4"
error G group S.Item by (name) where count() > 0 message "g" tags "t5"
error Q for each r in S.Item message "q" tags "t6"
error N require any S.Item message "n" tags "t7"
"#;
    let files = [("a.s", "item a 1\nitem a 2\nraw\n")];

    // Act.
    let plan = execute("plan", def, &[]);
    let parsed = execute("parse", def, &files);
    let analyzed = execute("analyze", def, &files);

    // Assert.
    assert!(plan.starts_with(r#"{"ok":true,"#), "plan: {plan}");
    assert!(plan.contains(r#""tags":["t1"]"#), "plan: {plan}");
    assert!(plan.contains(r#""tags":["t2"]"#), "plan: {plan}");
    assert!(plan.contains(r#""tags":["t3"]"#), "plan: {plan}");
    assert!(plan.contains(r#""tags":["t4"]"#), "plan: {plan}");
    assert!(plan.contains(r#""tags":["t5"]"#), "plan: {plan}");
    assert!(plan.contains(r#""tags":["t6"]"#), "plan: {plan}");
    assert!(plan.contains(r#""tags":["t7"]"#), "plan: {plan}");
    assert!(plan.contains(r#""excludes":["skip/*"]"#), "plan: {plan}");
    assert!(plan.contains(r#""fileSet":"App""#), "plan: {plan}");
    assert!(parsed.contains(r#""reportCapture":null"#), "parsed: {parsed}");
    assert!(parsed.contains(r#""wherePassed":null"#), "parsed: {parsed}");
    assert!(analyzed.contains(r#""ruleId":"FACT_DEFERRED""#), "analyzed: {analyzed}");
}

#[test]
fn inspect_all_reports_group_trace_and_fact_extraction_evaluation_errors() {
    // Arrange.
    let group_err_def = r#"
source S from "*.s" {
  fact Item match "item" k:ident v:ident
}
error G group S.Item by (k) where sum(v) > 0 message "g"
"#;
    let fact_err_def = r#"
source S from "*.s" {
  fact Item match "item" v:ident {
    bad = v - 1
  }
  warn R for each i in Item message "{i.bad}"
}
"#;
    let files = [("a.s", "item k notanint")];

    // Act.
    let group_err = execute("inspectAll", group_err_def, &files);
    let fact_err = execute("inspectAll", fact_err_def, &files);
    let analyze_fact_err = execute("analyze", fact_err_def, &files);

    // Assert.
    assert!(group_err.contains(r#""kind":"evaluation""#), "group_err: {group_err}");
    assert!(fact_err.contains(r#""kind":"evaluation""#), "fact_err: {fact_err}");
    assert!(
        analyze_fact_err.contains(r#""kind":"evaluation""#),
        "analyze_fact_err: {analyze_fact_err}"
    );
}

#[test]
fn plan_and_analyze_serialize_rule_fix_and_diagnostic_edit() {
    // Arrange.
    let def = r#"
source S from "*.s" {
  warn USE_MAP_GET
    forbid "app" "." verb:ident
    where verb == "Get"
    report verb
    message "Use MapGet."
    fix "MapGet"
}
"#;
    let files = [("a.s", "app.Get()")];

    // Act.
    let plan = execute("plan", def, &[]);
    let analyzed = execute("analyze", def, &files);

    // Assert.
    assert!(plan.contains(r#""fix":"\"MapGet\"""#), "plan: {plan}");
    assert!(
        analyzed.contains(r#""fix":{"span":{"start":4,"end":7},"replacement":"MapGet"}"#),
        "analyzed: {analyzed}"
    );
}
