// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Additional end-to-end characterization tests for `rspot` CLI commands and edge paths.
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempWorkspace {
    root: PathBuf,
}

impl TempWorkspace {
    fn new(name: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("rspot_cov_{name}_{}_{id}", std::process::id()));
        let _ = fs::remove_dir_all(&root);

        fs::create_dir_all(&root).expect("create temp workspace");
        Self { root }
    }

    fn write(&self, relative: &str, content: &str) -> PathBuf {
        let path = self.root.join(relative);

        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent dirs");
        }

        fs::write(&path, content).expect("write fixture");

        path
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_rspot"))
            .args(args)
            .output()
            .expect("run rspot binary")
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn plan_renders_imports_all_rule_kinds_relations_and_exemptions() {
    // Arrange.
    let ws = TempWorkspace::new("plan_full");

    ws.write(
        "helpers.rspot",
        r#"
define is_bad(x) = x == "bad"
files App = "**/*.s" excluding "skip/**"
"#,
    );
    let main = ws.write(
        "rules.rspot",
        r#"
import "helpers.rspot"

source S from App excluding "gen/**" {
  ignore comments "//", "/*".."*/"
  ignore strings "\"", "`", "{".."}" except "$\"".."{"
  fact Item match "item" name:ident val:int {
    ext = count(matching T.Cfg on (name))
  }
  fact Other match "other" name:ident val:int
  error DUP unique Item by (name) excluding "skip/**" message "dup {name}" why "Keep unique." tags "t1"
  info BAD_PAT
    forbid "bad" ... "end" target:ident
    where is_bad(target)
    excluding "skip/**"
    report target
    message "bad {target}"
    why "Avoid bad."
    tags "t2"
  warn FACT_RULE for each i in Item where i.ext == 0 message "no cfg {i.name}" why "Add cfg." tags "t3"
}

source T from "**/*.t" {
  fact Cfg match "cfg" name:ident
  fact Allow match "allow" name:ident
}

derive D.Inner from S.Item join T.Cfg as c on (name == name) where name != "skip"
derive D.Left from S.Item left join T.Cfg as c on (name == name)
derive D.Union from S.Item union S.Item
derive D.TransUnbounded from S.Item transitive on (name == name) as end

error NEED_CFG
  require S.Item matching T.Cfg on (name)
  unless name == "sys"
  unless matching T.Allow on (name)
  message "need {name}"
  why "Configure."
  tags "t4"

error J_FORBID_POS forbid S.Item before T.Cfg unless same line as S.Other message "pos"
error J_WITHIN forbid S.Item within T.Cfg message "w"
error J_AFTER forbid S.Item after T.Cfg message "a"
error J_SAME forbid S.Item same line as T.Cfg message "sl"
error J_ADJ forbid S.Item adjacent to T.Cfg message "adj"

error G_RULE
  group S.Item by (name)
  where count() > 1 || count(T.Cfg) == 0 || sum(val) > 10
  message "grp {name}"
  why "Check group."
  tags "t5"

error Q_RULE for each r in D.Inner where r.c.matched message "q {r.name}" why "Check query." tags "t6"
error NEED_ANY require any T.Cfg message "need any" why "Add one." tags "t7"
"#,
    );

    // Act.
    let out = ws.run(&["plan", "--no-color", "--verbose", main.to_str().expect("utf8")]);
    let stdout = String::from_utf8_lossy(&out.stdout);

    // Assert.
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert!(stdout.contains("Definition files (load order)"));
    assert!(stdout.contains("Definitions"));
    assert!(stdout.contains("File sets"));
    assert!(stdout.contains("report target"));
    assert!(stdout.contains("transitive"));
    assert!(stdout.contains("union S.Item"));
    assert!(stdout.contains("unless"));
    assert!(stdout.contains("G_RULE"));
    assert!(stdout.contains("Q_RULE"));
    assert!(stdout.contains("NEED_ANY"));
}

#[test]
fn inspect_directory_renders_unique_group_and_join_traces_with_exemptions() {
    // Arrange.
    let ws = TempWorkspace::new("inspect_traces");
    let def = ws.write(
        "rules.rspot",
        r#"
source S from "**/*.s" {
  fact Item match "item" name:ident val:int {
    ext = count(matching T.Cfg on (name))
  }
  error DUP unique Item by (name) message "dup {name}"
}
source T from "**/*.t" {
  fact Cfg match "cfg" name:ident
  fact Allow match "allow" name:ident
}
error NEED_CFG
  require S.Item matching T.Cfg on (name)
  unless name == "sys"
  unless matching T.Allow on (name)
  message "need {name}"
error G_RULE
  group S.Item by (name)
  where count() > 1 || count(T.Cfg) == 0
  message "grp {name}"
"#,
    );
    ws.write(
        "src/a.s",
        "item dup 1\nitem dup 2\nitem sys 3\nitem waived 4\nitem ok 5\n",
    );
    ws.write("src/a.t", "cfg ok\nallow waived\n");
    let src_dir = ws.root.join("src");

    // Act.
    let out = ws.run(&[
        "inspect",
        "--no-color",
        def.to_str().expect("utf8"),
        src_dir.to_str().expect("utf8"),
    ]);
    let stdout = String::from_utf8_lossy(&out.stdout);

    // Assert.
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert!(stdout.contains("DUP"));
    assert!(stdout.contains("G_RULE"));
    assert!(stdout.contains("NEED_CFG"));
    assert!(stdout.contains("exempt"));
}

#[test]
fn inspect_single_file_with_fact_filter_and_empty_match() {
    // Arrange.
    let ws = TempWorkspace::new("inspect_filter");
    let def = ws.write(
        "rules.rspot",
        r#"
source S from "**/*.s" {
  fact Alpha match "a" k:ident
  fact Beta match "b" k:ident
}
"#,
    );
    let file = ws.write("one.s", "a foo\nb bar\n");

    // Act.
    let hit = ws.run(&[
        "inspect",
        "--no-color",
        "--fact",
        "Alpha",
        def.to_str().expect("utf8"),
        file.to_str().expect("utf8"),
    ]);
    let miss = ws.run(&[
        "inspect",
        "--no-color",
        "--fact",
        "Gamma",
        def.to_str().expect("utf8"),
        file.to_str().expect("utf8"),
    ]);
    let hit_out = String::from_utf8_lossy(&hit.stdout);
    let miss_out = String::from_utf8_lossy(&miss.stdout);

    // Assert.
    assert!(hit.status.success() && hit_out.contains("Alpha") && !hit_out.contains("Beta"));
    assert!(miss.status.success() && miss_out.contains("0 fact(s)"));
}

#[test]
fn parse_renders_nested_match_where_outcomes_report_capture_and_fact_matches() {
    // Arrange.
    let ws = TempWorkspace::new("parse_full");
    let def = ws.write(
        "rules.rspot",
        r#"
source S from "**/*.s" {
  fact Entry match "entry" body:braces match (k:ident "=" v:int)
  warn BAD
    forbid "rule" body:braces
    match (name:ident "=" val:int)
    where val > 10
    message "bad {name}"
  warn REP
    forbid "flag" target:ident
    report target
    message "flag {target}"
}
"#,
    );
    let file = ws.write("a.s", "entry { a = 1 }\nrule { x = 5 y = 20 }\nflag boom\n");

    // Act.
    let out = ws.run(&[
        "parse",
        "--no-color",
        def.to_str().expect("utf8"),
        file.to_str().expect("utf8"),
    ]);
    let stdout = String::from_utf8_lossy(&out.stdout);

    // Assert.
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert!(stdout.contains("Entry"));
    assert!(stdout.contains("BAD"));
    assert!(stdout.contains("REP"));
    assert!(stdout.contains("report"));
}

#[test]
fn tokenize_formats_all_token_pattern_kinds_and_escape_previews() {
    // Arrange.
    let ws = TempWorkspace::new("tok_patterns");
    let def = ws.write(
        "rules.rspot",
        r#"
source S from "**/*.s" {
  token hex = "0x" ('0'..'9' | 'a'..'f')+
  warn R forbid hex str newline parens braces brackets "\t" message "m"
}
"#,
    );
    let file = ws.write("a.s", "0x1a \"hi\"\t(1) {2} [3]\n");

    // Act.
    let out = ws.run(&[
        "tokenize",
        "--no-color",
        def.to_str().expect("utf8"),
        file.to_str().expect("utf8"),
    ]);
    let stdout = String::from_utf8_lossy(&out.stdout);

    // Assert.
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert!(stdout.contains("custom"), "stdout: {stdout}");
    assert!(stdout.contains("str"), "stdout: {stdout}");
    assert!(stdout.contains("newline"), "stdout: {stdout}");
    assert!(stdout.contains(r#"token("\t")"#), "stdout: {stdout}");
}

#[test]
fn analyze_html_output_and_error_paths_behave_as_expected() {
    // Arrange.
    let ws = TempWorkspace::new("analyze_html");
    let def = ws.write(
        "rules.rspot",
        r#"
source S from "**/*.s" {
  ignore comments "//"
  warn NO_BAD forbid "bad" message "Remove bad." why "Keep clean."
}
"#,
    );
    ws.write("src/a.s", "bad\n// spot:ignore NO_BAD -- temp\nbad\n");
    let src_dir = ws.root.join("src");
    let html_path = ws.root.join("report.html");
    let missing_def = ws.root.join("missing.rspot");

    // Act.
    let html = ws.run(&[
        "analyze",
        "--no-cache",
        "--format",
        "html",
        def.to_str().expect("utf8"),
        src_dir.to_str().expect("utf8"),
    ]);
    let bad_plan = ws.run(&["plan", "--no-color", missing_def.to_str().expect("utf8")]);
    let bad_test = ws.run(&["test", "--no-color", missing_def.to_str().expect("utf8")]);
    let bad_tok = ws.run(&[
        "tokenize",
        "--no-color",
        missing_def.to_str().expect("utf8"),
        src_dir.to_str().expect("utf8"),
    ]);
    let bad_group = ws.run(&[
        "analyze",
        "--no-color",
        "--group-by",
        "invalid",
        def.to_str().expect("utf8"),
        src_dir.to_str().expect("utf8"),
    ]);

    // Assert.
    let html_stdout = String::from_utf8_lossy(&html.stdout).to_lowercase();
    assert!(html.status.code() == Some(0) || html.status.code() == Some(1));
    assert!(
        html_stdout.contains("<!doctype html>"),
        "html: {}",
        String::from_utf8_lossy(&html.stderr)
    );
    let _ = html_path;
    assert_eq!(bad_plan.status.code(), Some(1));
    assert_eq!(bad_test.status.code(), Some(1));
    assert_eq!(bad_tok.status.code(), Some(1));
    assert_eq!(bad_group.status.code(), Some(1));
}

#[test]
fn analyze_html_bundles_full_imported_suite_and_reports_baseline_errors() {
    // Arrange.
    let ws = TempWorkspace::new("html_bundle");
    ws.write(
        "helpers.rspot",
        r#"
define is_bad(x) = x == "bad"
files App = "**/*.s" excluding "skip/**"
"#,
    );
    let def = ws.write(
        "rules.rspot",
        r#"
import "helpers.rspot"
source S from App {
  ignore comments "//"
  fact Item match "item" name:ident val:int {
    ext = count(matching T.Cfg on (name))
  }
  error DUP unique Item by (name) message "dup {name}"
  warn PAT forbid "bad" target:ident where is_bad(target) message "bad {target}"
  warn FACT_R for each i in Item where i.ext == 0 message "no cfg {i.name}"
}
source T from "**/*.t" {
  fact Cfg match "cfg" name:ident
  fact Allow match "allow" name:ident
}
derive D.Join from S.Item left join T.Cfg as c on (name == name)
error NEED_CFG
  require S.Item matching T.Cfg on (name)
  unless name == "sys"
  unless matching T.Allow on (name)
  message "need {name}"
error G_RULE group S.Item by (name) where count() > 1 || count(T.Cfg) == 0 message "grp {name}"
error Q_RULE for each r in D.Join where !r.c.matched message "q {r.name}"
error NEED_ANY require any T.Cfg message "need any"
"#,
    );

    ws.write("src/a.s", "item dup 1\nitem dup 2\nitem sys 3\nbad bad\n");
    ws.write("src/a.t", "cfg ok\n");
    let src_dir = ws.root.join("src");
    let bad_baseline = ws.write("bad.baseline.json", "{not valid json");
    let good_baseline = ws.root.join("ok.baseline.json");

    // Act.
    let html = ws.run(&[
        "analyze",
        "--no-cache",
        "--format",
        "html",
        def.to_str().expect("utf8"),
        src_dir.to_str().expect("utf8"),
    ]);
    let bad_bl = ws.run(&[
        "analyze",
        "--no-cache",
        "--no-color",
        "--baseline",
        bad_baseline.to_str().expect("utf8"),
        def.to_str().expect("utf8"),
        src_dir.to_str().expect("utf8"),
    ]);
    let write_bl = ws.run(&[
        "analyze",
        "--no-cache",
        "--no-color",
        "--write-baseline",
        good_baseline.to_str().expect("utf8"),
        def.to_str().expect("utf8"),
        src_dir.to_str().expect("utf8"),
    ]);

    // Assert.
    let html_stdout = String::from_utf8_lossy(&html.stdout);

    assert!(
        html_stdout.contains("DUP")
            && html_stdout.contains("PAT")
            && html_stdout.contains("FACT_R")
            && html_stdout.contains("NEED_CFG")
            && html_stdout.contains("G_RULE")
            && html_stdout.contains("Q_RULE")
    );

    assert_eq!(bad_bl.status.code(), Some(1));
    assert!(write_bl.status.success() && good_baseline.exists());
}

#[test]
fn analyze_baseline_rejects_malformed_schemas_and_suppresses_matching_findings() {
    // Arrange.
    let ws = TempWorkspace::new("baseline_errors");
    let def = ws.write(
        "rules.rspot",
        r#"source S from "**/*.s" { warn NO_BAD forbid "bad" message "bad" }"#,
    );
    ws.write("src/a.s", "bad\n");
    let src_dir = ws.root.join("src");
    let bad_cases = [
        ("empty.json", "{}", "missing required 'version'"),
        ("no_entries.json", r#"{"version":1}"#, "missing required 'entries'"),
        (
            "unknown.json",
            r#"{"version":1,"entries":[],"extra":1}"#,
            "Unknown baseline field",
        ),
        (
            "trailing.json",
            r#"{"version":1,"entries":[]} trailing"#,
            "Unexpected trailing content",
        ),
        (
            "version.json",
            r#"{"version":99,"entries":[]}"#,
            "Unsupported baseline version",
        ),
    ];
    let good = ws.root.join("good.json");

    // Act.
    let results: Vec<bool> = bad_cases
        .iter()
        .map(|(name, body, expected)| {
            let path = ws.write(name, body);
            let out = ws.run(&[
                "analyze",
                "--no-cache",
                "--no-color",
                "--baseline",
                path.to_str().expect("utf8"),
                def.to_str().expect("utf8"),
                src_dir.to_str().expect("utf8"),
            ]);
            out.status.code() == Some(1) && String::from_utf8_lossy(&out.stderr).contains(expected)
        })
        .collect();
    let _ = ws.run(&[
        "analyze",
        "--no-cache",
        "--no-color",
        "--write-baseline",
        good.to_str().expect("utf8"),
        def.to_str().expect("utf8"),
        src_dir.to_str().expect("utf8"),
    ]);
    let clean = ws.run(&[
        "analyze",
        "--no-cache",
        "--no-color",
        "--baseline",
        good.to_str().expect("utf8"),
        def.to_str().expect("utf8"),
        src_dir.to_str().expect("utf8"),
    ]);

    // Assert.
    assert!(results.iter().all(|&ok| ok));
    assert_eq!(clean.status.code(), Some(0));
}

#[test]
fn analyze_html_bundles_derive_union_filter_computed_and_cross_file_sources() {
    // Arrange.
    let ws = TempWorkspace::new("html_union");
    let valid_def = ws.write(
        "valid.rspot",
        r#"
source S from "**/*.s" {
  fact Item match "item" name:ident {
    has_cfg = exists matching T.Cfg on (name)
  }
}
source T from "**/*.t" {
  fact Cfg match "cfg" name:ident
}
derive D.Combined from S.Item union S.Item
  where exists matching T.Cfg on (name)
  {
    cnt = count(matching T.Cfg on (name))
  }
error E_COMB for each r in D.Combined where r.cnt > 0 message "comb {r.name}"
"#,
    );
    ws.write("src/a.s", "item foo\n");
    ws.write("src/a.t", "cfg foo\n");
    let src_dir = ws.root.join("src");

    // Act.
    let html = ws.run(&[
        "analyze",
        "--no-cache",
        "--format",
        "html",
        valid_def.to_str().expect("utf8"),
        src_dir.to_str().expect("utf8"),
    ]);

    // Assert.
    assert!(String::from_utf8_lossy(&html.stdout).contains("E_COMB"));
}

#[test]
fn inspect_parse_and_tokenize_report_missing_def_unmatched_glob_and_eval_errors() {
    // Arrange.
    let ws = TempWorkspace::new("cli_errors");
    let missing = ws.root.join("missing.rspot");
    let unmatched_def = ws.write("unmatched.rspot", r#"source S from "**/*.s" {}"#);
    let other_file = ws.write("src/a.txt", "hello");
    let eval_err_def = ws.write(
        "eval_err.rspot",
        r#"
source S from "**/*.s" {
  fact Item match "item" k:ident v:ident {
    bad = v - 1
  }
  warn BAD_CMP forbid "num" v:ident where v > 5 message "m"
}
"#,
    );
    let group_err_def = ws.write(
        "group_err.rspot",
        r#"
source S from "**/*.s" {
  fact Item match "item" k:ident v:ident
}
error G group S.Item by (k) where sum(v) > 0 message "g"
"#,
    );

    let bad_s = ws.write("src/a.s", "item k notanint\nnum xyz\n");
    let src_dir = ws.root.join("src");

    let m = missing.to_str().expect("utf8");
    let u = unmatched_def.to_str().expect("utf8");
    let o = other_file.to_str().expect("utf8");
    let e = eval_err_def.to_str().expect("utf8");
    let g = group_err_def.to_str().expect("utf8");
    let b = bad_s.to_str().expect("utf8");
    let d = src_dir.to_str().expect("utf8");

    // Act.
    let codes = [
        ws.run(&["inspect", "--no-color", m, b]).status.code(),
        ws.run(&["inspect", "--no-color", u, o]).status.code(),
        ws.run(&["inspect", "--no-color", e, d]).status.code(),
        ws.run(&["inspect", "--no-color", g, d]).status.code(),
        ws.run(&["parse", "--no-color", m, b]).status.code(),
        ws.run(&["parse", "--no-color", u, o]).status.code(),
        ws.run(&["parse", "--no-color", e, b]).status.code(),
        ws.run(&["tokenize", "--no-color", u, o]).status.code(),
    ];

    // Assert.
    // TODO: verify quirk — inspect/parse/tokenize exit 0 on unmatched globs (unlike rspot-wasm).
    assert_eq!(
        codes,
        [Some(1), Some(0), Some(1), Some(1), Some(1), Some(0), Some(1), Some(0)]
    );
}

#[test]
fn analyze_baseline_entry_parser_rejects_malformed_entries_and_accepts_escapes() {
    // Arrange.
    let ws = TempWorkspace::new("baseline_entries");
    let def = ws.write(
        "rules.rspot",
        r#"source S from "**/*.s" { warn R forbid "x" message "m" }"#,
    );
    ws.write("src/a.s", "clean\n");
    let src_dir = ws.root.join("src");
    let bad_entries = [
        (
            "bad_key.json",
            r#"{"version":1,"entries":[{"bad":1}]}"#,
            "Unknown baseline entry field",
        ),
        (
            "no_rule.json",
            r#"{"version":1,"entries":[{"path":"a","fingerprint":"f","count":1}]}"#,
            "missing 'ruleId'",
        ),
        (
            "no_path.json",
            r#"{"version":1,"entries":[{"ruleId":"R","fingerprint":"f","count":1}]}"#,
            "missing 'path'",
        ),
        (
            "no_fp.json",
            r#"{"version":1,"entries":[{"ruleId":"R","path":"a","count":1}]}"#,
            "missing 'fingerprint'",
        ),
        (
            "no_cnt.json",
            r#"{"version":1,"entries":[{"ruleId":"R","path":"a","fingerprint":"f"}]}"#,
            "missing 'count'",
        ),
        (
            "bad_int.json",
            r#"{"version":1,"entries":[{"ruleId":"R","path":"a","fingerprint":"f","count":"x"}]}"#,
            "Expected integer",
        ),
        (
            "bad_esc.json",
            r#"{"version":1,"entries":[{"ruleId":"R\q","path":"a","fingerprint":"f","count":1}]}"#,
            "Invalid escape",
        ),
        (
            "unterm.json",
            r#"{"version":1,"entries":[{"ruleId":"R"#,
            "Unterminated string",
        ),
        (
            "short_u.json",
            r#"{"version":1,"entries":[{"ruleId":"\u12","path":"a","fingerprint":"f","count":1}]}"#,
            "Invalid unicode escape",
        ),
        (
            "eof_u.json",
            r#"{"version":1,"entries":[{"ruleId":"\u12"#,
            "Incomplete unicode escape",
        ),
    ];
    let valid_esc = ws.write(
        "escapes.json",
        r#"{"version":1,"entries":[{"ruleId":"\"\\\/\b\f\n\r\t\u0041","path":"a","fingerprint":"f","count":1}]}"#,
    );
    let d = def.to_str().expect("utf8");
    let s = src_dir.to_str().expect("utf8");

    // Act.
    for (name, body, expected) in bad_entries {
        let p = ws.write(name, body);
        let out = ws.run(&[
            "analyze",
            "--no-cache",
            "--no-color",
            "--baseline",
            p.to_str().expect("utf8"),
            d,
            s,
        ]);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.code() == Some(1) && stderr.contains(expected),
            "{name}: {stderr}"
        );
    }
    let esc_ok = ws.run(&[
        "analyze",
        "--no-cache",
        "--no-color",
        "--baseline",
        valid_esc.to_str().expect("utf8"),
        d,
        s,
    ]);
    let both = ws.run(&[
        "analyze",
        "--no-cache",
        "--no-color",
        "--baseline",
        valid_esc.to_str().expect("utf8"),
        "--write-baseline",
        valid_esc.to_str().expect("utf8"),
        d,
        s,
    ]);

    // Assert.
    assert_eq!(esc_ok.status.code(), Some(0));
    assert!(both.status.code() == Some(1) && String::from_utf8_lossy(&both.stderr).contains("Cannot combine"));
}

#[test]
fn analyze_cached_and_uncached_report_missing_dir_eval_error_and_bad_baseline_dest() {
    // Arrange.
    let ws = TempWorkspace::new("analyze_errs");
    let eval_def = ws.write(
        "eval.rspot",
        r#"source S from "**/*.s" { warn BAD forbid "num" v:ident where v > 5 message "m" }"#,
    );

    let simple_def = ws.write(
        "simple.rspot",
        r#"source S from "**/*.s" { warn R forbid "x" message "m" }"#,
    );
    ws.write("src/a.s", "num xyz\n");
    let src_dir = ws.root.join("src");
    let missing_dir = ws.root.join("does_not_exist");
    let ed = eval_def.to_str().expect("utf8");
    let sd = simple_def.to_str().expect("utf8");
    let dir_str = src_dir.to_str().expect("utf8");
    let miss_str = missing_dir.to_str().expect("utf8");

    // Act.
    let codes = [
        ws.run(&["analyze", "--no-color", ed, dir_str]).status.code(),
        ws.run(&["analyze", "--no-cache", "--no-color", ed, dir_str])
            .status
            .code(),
        ws.run(&["analyze", "--no-color", sd, miss_str]).status.code(),
        ws.run(&["analyze", "--no-cache", "--no-color", sd, miss_str])
            .status
            .code(),
        ws.run(&[
            "analyze",
            "--no-cache",
            "--no-color",
            "--write-baseline",
            dir_str,
            sd,
            dir_str,
        ])
        .status
        .code(),
    ];

    // Assert.
    assert_eq!(codes, [Some(1); 5]);
}

#[test]
fn analyze_html_bundles_defines_in_nested_expression_positions() {
    // Arrange.
    let ws = TempWorkspace::new("html_defines");
    let def = ws.write(
        "rules.rspot",
        r#"
define tag(x) = x.lower()
define ok_val(x) = x in ("a", "b")
source S from "**/*.s" {
  fact Item match "item" raw:ident vals:parens {
    label = tag(raw) + ""
    res = resolve(tag(raw), matching T.Var on (raw), v)
    in_set = ok_val(tag(raw))
    any_ok = any x in vals by "," (ok_val(tag(x)))
    first_x = item(vals, ",", 0)
  }
  warn R_FACT
    for each i in Item
    where i.in_set && i.any_ok && !(i.first_x == "")
    message "{i.label} {i.res}"
}
source T from "**/*.t" {
  fact Var match "var" raw:ident v:str
}
error J
  forbid S.Item matching T.Var on (raw)
  unless ok_val(tag(raw))
  message "j"
error G
  group S.Item by (raw)
  where count() > 0 && ok_val(tag(raw))
  message "g"
error Q
  for each i in S.Item
  where ok_val(tag(i.raw)) && i.res != ""
  message "q"
"#,
    );
    ws.write("src/a.s", "item a (a,b)\n");
    ws.write("src/a.t", "var a \"ok\"\n");
    let src_dir = ws.root.join("src");

    // Act.
    let html = ws.run(&[
        "analyze",
        "--no-cache",
        "--format",
        "html",
        def.to_str().expect("utf8"),
        src_dir.to_str().expect("utf8"),
    ]);

    // Assert.
    let stdout = String::from_utf8_lossy(&html.stdout);
    let stderr = String::from_utf8_lossy(&html.stderr);
    assert!(
        stdout.contains("R_FACT") && stdout.contains("G") && stdout.contains("Q"),
        "stderr: {stderr}"
    );
}

#[test]
fn analyze_baseline_unicode_surrogates_and_invalid_scalars() {
    // Arrange.
    let ws = TempWorkspace::new("baseline_unicode");
    let def = ws.write(
        "rules.rspot",
        r#"source S from "**/*.s" { warn R forbid "x" message "m" }"#,
    );

    ws.write("src/a.s", "clean\n");
    let d = def.to_str().expect("utf8");
    let s = ws.root.join("src").to_str().expect("utf8").to_string();
    let valid_surr = ws.write(
        "surr.json",
        r#"{"version":1,"entries":[{"ruleId":"\uD83D\uDE00","path":"a","fingerprint":"f","count":1}]}"#,
    );

    let bad_hex = ws.write(
        "bad_hex.json",
        r#"{"version":1,"entries":[{"ruleId":"\uZZZZ","path":"a","fingerprint":"f","count":1}]}"#,
    );

    let lone_high = ws.write(
        "lone.json",
        r#"{"version":1,"entries":[{"ruleId":"\uD83D","path":"a","fingerprint":"f","count":1}]}"#,
    );

    // Act.
    let ok = ws.run(&[
        "analyze",
        "--no-cache",
        "--no-color",
        "--baseline",
        valid_surr.to_str().expect("utf8"),
        d,
        &s,
    ]);
    let hex_err = ws.run(&[
        "analyze",
        "--no-cache",
        "--no-color",
        "--baseline",
        bad_hex.to_str().expect("utf8"),
        d,
        &s,
    ]);
    let lone_err = ws.run(&[
        "analyze",
        "--no-cache",
        "--no-color",
        "--baseline",
        lone_high.to_str().expect("utf8"),
        d,
        &s,
    ]);

    // Assert.
    assert_eq!(ok.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&hex_err.stderr).contains("Invalid unicode escape"));
    assert!(String::from_utf8_lossy(&lone_err.stderr).contains("Invalid unicode scalar"));
}

#[test]
fn definition_loader_reports_group_query_require_any_and_cross_plan_errors() {
    // Arrange.
    let ws = TempWorkspace::new("def_errors");
    let cases = [
        (
            "bad_group.rspot",
            "source S from \"*.s\" { fact A match \"a\" k:ident }\n\
             error G group S.Missing by (k) where count() > 0 message \"g\"",
        ),
        (
            "bad_query.rspot",
            "source S from \"*.s\" { fact A match \"a\" k:ident }\n\
             error Q for each r in S.Missing message \"q\"",
        ),
        (
            "bad_req.rspot",
            "source S from \"*.s\" { fact A match \"a\" k:ident }\n\
             error N require any S.Missing message \"n\"",
        ),
        (
            "bad_cross.rspot",
            "source S from \"*.s\" { fact A match \"a\" k:ident { x = count(matching S.Missing on (k)) } }",
        ),
    ];

    // Act.
    let codes: Vec<Option<i32>> = cases
        .iter()
        .map(|(name, body)| {
            let p = ws.write(name, body);

            ws.run(&["plan", "--no-color", p.to_str().expect("utf8")]).status.code()
        })
        .collect();

    // Assert.
    assert_eq!(codes, vec![Some(1); 4]);
}

#[test]
fn tokenize_multi_source_and_missing_target_files_cover_remaining_cli_branches() {
    // Arrange.
    let ws = TempWorkspace::new("tok_multi");
    let def = ws.write(
        "rules.rspot",
        r#"
source A from "**/*.s" {
  warn R1 forbid "x" message "m"
}
source B from "**/*.s" {
  warn R2 forbid "y" message "m"
}
"#,
    );

    let file = ws.write("a.s", "x y\n");
    let missing = ws.root.join("missing.s");
    let d = def.to_str().expect("utf8");
    let f = file.to_str().expect("utf8");
    let m = missing.to_str().expect("utf8");

    // Act.
    let multi = ws.run(&["tokenize", "--no-color", d, f]);
    let miss_tok = ws.run(&["tokenize", "--no-color", d, m]);
    let miss_parse = ws.run(&["parse", "--no-color", d, m]);
    let multi_out = String::from_utf8_lossy(&multi.stdout);

    // Assert.
    assert!(multi.status.success() && multi_out.contains("Source A:") && multi_out.contains("Source B:"));
    assert_eq!((miss_tok.status.code(), miss_parse.status.code()), (Some(1), Some(1)));
}

#[test]
fn analyze_reports_cross_fact_and_group_eval_errors_in_directory_mode() {
    // Arrange.
    let ws = TempWorkspace::new("analyze_cross_errs");
    let group_def = ws.write(
        "group.rspot",
        r#"
source S from "**/*.s" {
  fact Item match "item" k:ident v:ident
}
error G group S.Item by (k) where sum(v) > 0 message "g"
"#,
    );
    let cross_def = ws.write(
        "cross.rspot",
        r#"
source S from "**/*.s" {
  fact Item match "item" k:ident v:ident {
    total = sum(matching S.Item on (k), v)
  }
}
error Q for each i in S.Item where i.total > 0 message "q"
"#,
    );

    ws.write("src/a.s", "item k notanint\nitem k alsobad\n");
    let dir = ws.root.join("src");
    let d = dir.to_str().expect("utf8");

    // Act.
    let g_err = ws.run(&[
        "analyze",
        "--no-cache",
        "--no-color",
        group_def.to_str().expect("utf8"),
        d,
    ]);
    let c_err = ws.run(&[
        "analyze",
        "--no-cache",
        "--no-color",
        cross_def.to_str().expect("utf8"),
        d,
    ]);

    // Assert.
    assert_eq!((g_err.status.code(), c_err.status.code()), (Some(1), Some(1)));
}
