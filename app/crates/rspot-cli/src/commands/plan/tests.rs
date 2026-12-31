// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Unit tests for `rspot plan` text and colored rendering.
use rspot_cmd::CommandIo;
use rspot_core::{
    DefineEnv, Interner, collect_define_expansions, lower_cross_fact_plan, lower_derived_rules,
    lower_group_rules_with_derived, lower_join_rules_with_derived, lower_query_rules, lower_require_any_rules,
    lower_source_with_defines, parse_definition_file,
};
use rspot_output::TreeNode;

use super::{PlanRenderOptions, format_plan_summary, render_full_plan, render_tree};
use crate::definition::{CompiledSuite, LoadedDefinition};

fn load_fixture(source: &str) -> LoadedDefinition {
    let ast = parse_definition_file(source).unwrap();
    let mut interner = Interner::new();
    let mut plans = Vec::new();

    let define_env = DefineEnv::compile(&ast.defines).unwrap();
    let all_sources: Vec<_> = ast.all_sources().collect();

    for source_ast in &all_sources {
        plans.push(lower_source_with_defines(source_ast, &define_env, &mut interner).unwrap());
    }

    let expansions = collect_define_expansions(
        &all_sources,
        &ast.derive_rules,
        &ast.join_rules,
        &ast.group_rules,
        &ast.query_rules,
        &define_env,
    );
    let derives = lower_derived_rules(&ast.derive_rules, &plans, &interner).unwrap();
    let cross_plan = lower_cross_fact_plan(&plans, &derives, &interner).unwrap();
    let joins = lower_join_rules_with_derived(&ast.join_rules, &plans, &derives, &mut interner).unwrap();
    let groups = lower_group_rules_with_derived(&ast.group_rules, &plans, &derives, &mut interner).unwrap();
    let queries = lower_query_rules(&ast.query_rules, &plans, &derives, &mut interner).unwrap();
    let require_any = lower_require_any_rules(&ast.require_any_rules, &plans, &derives, &mut interner).unwrap();

    LoadedDefinition {
        text: source.to_string(),
        suite: CompiledSuite {
            defines: define_env.defs().to_vec(),
            file_sets: Vec::new(),
            patterns: Vec::new(),
            expansions,
            plans,
            derives,
            cross_plan,
            joins,
            groups,
            queries,
            require_any,
            interner,
        },
        ast,
        imports: Vec::new(),
        origin_files: Vec::new(),
    }
}

fn render_plan(loaded: &LoadedDefinition, color: bool) -> String {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut io = CommandIo {
        stdout: &mut stdout,
        stderr: &mut stderr,
        color,
    };

    render_full_plan(
        loaded,
        "rules.rspot",
        PlanRenderOptions { color, verbose: false },
        &mut io,
    );

    String::from_utf8(stdout).unwrap()
}

#[test]
fn render_full_plan_with_color_matches_cli_layout_and_palette() {
    // Arrange.
    let loaded = load_fixture(
        r#"
source App from "**/*.txt" {
  error E_RULE forbid "a" message "m" why "Keep clean."
  warn W_RULE forbid "b" message "m"
  info I_RULE forbid "c" message "m"
}
"#,
    );

    // Act.
    let output = render_plan(&loaded, true);

    // Assert.
    assert_eq!(
        output,
        concat!(
            "  \x1b[1mPlan for rules.rspot\x1b[0m\n",
            "  \x1b[90mPipeline: 1. Scan & extract\x1b[0m\n",
            "  \x1b[90mDry run: shows what will run without scanning any files.\x1b[0m\n\n",
            "  \x1b[1m1. Scan & extract\x1b[0m\n",
            "  \x1b[90mSelects matching files, skips ignored syntax, extracts facts, ",
            "and runs per-file rules.\x1b[0m\n\n",
            "  \x1b[90m└── \x1b[0m\x1b[1;36mApp\x1b[0m  \x1b[90m(**/*.txt)\x1b[0m\n",
            "  \x1b[90m    └── \x1b[0m\x1b[90mrules (checked per file)\x1b[0m\n",
            "  \x1b[90m        ├── \x1b[0m\x1b[1;31m×\x1b[0m \x1b[1mE_RULE\x1b[0m  ",
            "\x1b[90mflags matching code pattern\x1b[0m\n",
            "  \x1b[90m        │   └── \x1b[0m\x1b[90mwhy: Keep clean.\x1b[0m\n",
            "  \x1b[90m        │\x1b[0m\n",
            "  \x1b[90m        ├── \x1b[0m\x1b[1;33m▲\x1b[0m \x1b[1mW_RULE\x1b[0m  ",
            "\x1b[90mflags matching code pattern\x1b[0m\n",
            "  \x1b[90m        └── \x1b[0m\x1b[36mℹ\x1b[0m \x1b[1mI_RULE\x1b[0m  ",
            "\x1b[90mflags matching code pattern\x1b[0m\n\n",
            "\x1b[90m────────────────────────────────────────────────────────────\x1b[0m\n",
            "\x1b[1;32m✓\x1b[0m \x1b[1;32mSummary\x1b[0m  ",
            "\x1b[1;31m1 error\x1b[0m \x1b[90m·\x1b[0m ",
            "\x1b[1;33m1 warning\x1b[0m \x1b[90m·\x1b[0m ",
            "\x1b[36m1 info\x1b[0m \x1b[90m·\x1b[0m ",
            "1 source\n"
        )
    );
}

#[test]
fn render_full_plan_without_color_preserves_plain_format() {
    // Arrange.
    let loaded = load_fixture(
        r#"
source App from "**/*.txt" {
  fact Item match "item" name:ident
  error E_RULE forbid "a" message "m"
}
error NEED_ITEM require any App.Item message "missing"
"#,
    );

    // Act.
    let output = render_plan(&loaded, false);

    // Assert.
    assert_eq!(
        output,
        concat!(
            "Plan for rules.rspot\n",
            "Pipeline: 1. Scan & extract  ->  2. Cross-file rules\n",
            "Dry run: shows what will run without scanning any files.\n\n",
            "1. Scan & extract\n",
            "Selects matching files, skips ignored syntax, extracts facts, and runs per-file rules.\n\n",
            "└── App  (**/*.txt)\n",
            "    ├── facts (extracted from each file)\n",
            "    │   └── Item(name)\n",
            "    │\n",
            "    └── rules (checked per file)\n",
            "        └── error  E_RULE  flags matching code pattern\n\n",
            "2. Cross-file & cross-source rules\n",
            "Runs after all target files are scanned and derived facts are computed.\n\n",
            "└── error  NEED_ITEM  requires at least one App.Item fact\n\n",
            "Summary: 1 source, 1 fact, 2 rules (2 errors).\n"
        )
    );
}

#[test]
fn render_tree_with_color_indents_and_dims_connectors() {
    // Arrange.
    let root = TreeNode::new("Header")
        .child(TreeNode::new("first").child(TreeNode::new("nested")))
        .child(TreeNode::new("last"));

    // Act.
    let rendered = render_tree(&root, true);

    // Assert.
    assert_eq!(
        rendered,
        concat!(
            "  Header\n",
            "  \x1b[90m├── \x1b[0mfirst\n",
            "  \x1b[90m│   └── \x1b[0mnested\n",
            "  \x1b[90m│\x1b[0m\n",
            "  \x1b[90m└── \x1b[0mlast"
        )
    );
}

#[test]
fn format_plan_summary_with_zero_rules_dims_all_counts() {
    // Arrange.
    let loaded = load_fixture(r#"source App from "**/*.txt" {}"#);

    // Act.
    let rendered = format_plan_summary(&loaded.suite, true);

    // Assert.
    assert_eq!(
        rendered,
        concat!(
            "\x1b[90m────────────────────────────────────────────────────────────\x1b[0m\n",
            "\x1b[1;32m✓\x1b[0m \x1b[1;32mSummary\x1b[0m  ",
            "\x1b[90m0 errors\x1b[0m \x1b[90m·\x1b[0m ",
            "\x1b[90m0 warnings\x1b[0m \x1b[90m·\x1b[0m ",
            "\x1b[90m0 info\x1b[0m \x1b[90m·\x1b[0m ",
            "1 source"
        )
    );
}

#[test]
fn render_full_plan_formats_multiline_expansions_with_tree_indentation() {
    // Arrange.
    let loaded = load_fixture(
        r#"
define is_sys(ns) = ns == "System" || ns.startsWith("System.")
source Code from "**/*.cs" {
  warn ORDER forbid a:ident b:ident
    where !is_sys(a.compact()) && is_sys(b.compact())
    message "m"
}
"#,
    );

    // Act.
    let output = render_plan(&loaded, false);

    // Assert.
    assert!(
        output.contains(concat!(
            "            └── original: !is_sys(a.compact()) && is_sys(b.compact())\n",
            "                expands to:\n",
            "                  is_sys(a.compact()) -> ",
            "a.compact() == \"System\" || a.compact().startsWith(\"System.\")\n",
            "                  is_sys(b.compact()) -> ",
            "b.compact() == \"System\" || b.compact().startsWith(\"System.\")\n",
            "\n",
            "                expand result:\n",
            "                  !(\n",
            "                    a.compact() == \"System\"\n",
            "                    || a.compact().startsWith(\"System.\")\n",
            "                  )\n",
            "                  && (\n",
            "                    b.compact() == \"System\"\n",
            "                    || b.compact().startsWith(\"System.\")\n",
            "                  )"
        )),
        "unexpected output:\n{output}"
    );
}

#[test]
fn render_full_plan_marks_builtin_calls_as_no_expansion_needed() {
    // Arrange.
    let loaded = load_fixture(
        r#"
define is_long(text) = text.length() > 10
source Code from "**/*.cs" {
  warn CHECK forbid a:ident b:ident
    where !has_comment(a) && !has_comment(b) && is_long(a)
    message "m"
}
"#,
    );

    // Act.
    let output = render_plan(&loaded, false);

    // Assert.
    assert!(
        output.contains(concat!(
            "            └── original: !has_comment(a) && !has_comment(b) && is_long(a)\n",
            "                expands to:\n",
            "                  has_comment(a) -> No expansion needed.\n",
            "                  has_comment(b) -> No expansion needed.\n",
            "                  is_long(a) -> a.length() > 10\n",
            "\n",
            "                expand result:\n",
            "                  !has_comment(a) && !has_comment(b) && a.length() > 10"
        )),
        "unexpected output:\n{output}"
    );
}
