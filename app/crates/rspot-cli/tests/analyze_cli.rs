// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! End-to-end integration tests for the `rspot analyze` CLI command.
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
        let root = std::env::temp_dir().join(format!("rspot_cli_{name}_{}_{id}", std::process::id()));

        fs::create_dir_all(&root).unwrap();

        Self { root }
    }

    fn write(&self, relative: &str, content: &str) -> PathBuf {
        let path = self.root.join(relative);

        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }

        fs::write(&path, content).unwrap();

        path
    }

    fn run_analyze(&self, def_relative: &str) -> Output {
        self.run_analyze_with_flags(def_relative, &[])
    }

    fn run_analyze_with_flags(&self, def_relative: &str, flags: &[&str]) -> Output {
        let def_path = self.root.join(def_relative);

        Command::new(env!("CARGO_BIN_EXE_rspot"))
            .args(["analyze", "--no-color"])
            .args(flags)
            .arg(def_path)
            .arg(&self.root)
            .output()
            .unwrap()
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn analyze_error_rule_exits_with_failure() {
    // Arrange.
    let ws = TempWorkspace::new("err_exit");

    ws.write(
        "rules.rspot",
        r#"source txt from "**/*.txt" { error NO_TODO forbid "TODO" message "Remove TODO." }"#,
    );

    ws.write("notes/todo.txt", "ok\n  TODO");

    // Act.
    let output = ws.run_analyze("rules.rspot");

    // Assert.
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn analyze_error_rule_reports_finding_line() {
    // Arrange.
    let ws = TempWorkspace::new("err_out");
    ws.write(
        "rules.rspot",
        r#"source txt from "**/*.txt" { error NO_TODO forbid "TODO" message "Remove TODO." }"#,
    );

    ws.write("notes/todo.txt", "ok\n  TODO");

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--show-snippets"]);

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(stdout.contains(concat!(
        "[Error] NO_TODO (1)\n\n  notes/todo.txt@2:3 - Remove TODO.\n\n",
        "    2 |   TODO\n      |   ^^^^"
    )));
}

#[test]
fn analyze_warn_only_rule_exits_with_success() {
    // Arrange.
    let ws = TempWorkspace::new("warn_exit");

    ws.write(
        "rules.rspot",
        r#"source txt from "**/*.txt" { warn NO_TODO forbid "TODO" message "Remove TODO." }"#,
    );

    ws.write("notes/todo.txt", "TODO");

    // Act.
    let output = ws.run_analyze("rules.rspot");

    // Assert.
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn analyze_no_matches_reports_zero_findings() {
    // Arrange.
    let ws = TempWorkspace::new("clean");
    ws.write(
        "rules.rspot",
        r#"source txt from "**/*.txt" { error NO_TODO forbid "TODO" message "Remove TODO." }"#,
    );

    ws.write("notes/clean.txt", "all good");

    // Act.
    let output = ws.run_analyze("rules.rspot");

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(stdout.contains("Analyzed 1 file(s): 0 error(s), 0 warning(s), 0 info - Analysis took "));
}

#[test]
fn analyze_ignores_non_matching_extension() {
    // Arrange.
    let ws = TempWorkspace::new("ext_filter");

    ws.write(
        "rules.rspot",
        r#"source txt from "**/*.txt" { error NO_TODO forbid "TODO" message "Remove TODO." }"#,
    );

    ws.write("notes/todo.md", "TODO");

    // Act.
    let output = ws.run_analyze("rules.rspot");

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(stdout.contains("Analyzed 0 file(s): 0 error(s), 0 warning(s), 0 info - Analysis took "));
}

#[test]
fn analyze_invalid_definition_reports_line_and_column() {
    // Arrange.
    let ws = TempWorkspace::new("bad_def");
    ws.write(
        "rules.rspot",
        "source txt from \"*.txt\" {\n  urgent R forbid \"x\" message \"m\"\n}",
    );

    // Act.
    let output = ws.run_analyze("rules.rspot");

    // Assert.
    let stderr = String::from_utf8(output.stderr).unwrap();

    assert!(stderr.contains("rules.rspot@2:3 - "));
}

#[test]
fn analyze_multiple_from_and_excluding_filters_target_files() {
    // Arrange.
    let ws = TempWorkspace::new("from_excluding");
    ws.write(
        "rules.rspot",
        concat!(
            r#"source notes from "**/*.txt", "**/*.md" excluding "**/generated/**" "#,
            r#"{ error NO_TODO forbid "TODO" message "Remove TODO." }"#,
        ),
    );
    ws.write("docs/notes.txt", "TODO");
    ws.write("docs/readme.md", "clean");
    ws.write("src/generated/skip.txt", "TODO");
    ws.write("src/other.rs", "TODO");

    // Act.
    let output = ws.run_analyze("rules.rspot");

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(stdout.contains("Analyzed 2 file(s): 1 error(s), 0 warning(s), 0 info - Analysis took "));
}

#[test]
fn analyze_multi_source_join_reports_missing_companion_file() {
    // Arrange.
    let ws = TempWorkspace::new("multi_source_join");
    ws.write(
        "rules.rspot",
        concat!(
            "source AppSettings from \"**/appsettings.json\" { fact Settings match braces }\n",
            "source DevAppSettings from \"**/appsettings.Development.json\" { fact DevSettings match braces }\n",
            "warn MISSING_DEV require AppSettings.Settings matching DevAppSettings.DevSettings on (file.dir) ",
            "message \"Missing dev settings in '{file.dir}'.\"",
        ),
    );

    ws.write("svc-a/appsettings.json", "{}");
    ws.write("svc-a/appsettings.Development.json", "{}");
    ws.write("svc-b/appsettings.json", "{}");

    // Act.
    let output = ws.run_analyze("rules.rspot");

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(
        stdout.contains("[Warn] MISSING_DEV (1)\n\n  svc-b/appsettings.json@1:1 - Missing dev settings in 'svc-b'.")
    );
}

#[test]
fn analyze_multi_source_join_counts_all_matching_files() {
    // Arrange.
    let ws = TempWorkspace::new("multi_source_count");

    ws.write(
        "rules.rspot",
        concat!(
            "source AppSettings from \"**/appsettings.json\" { fact Settings match braces }\n",
            "source DevAppSettings from \"**/appsettings.Development.json\" { fact DevSettings match braces }\n",
            "warn MISSING_DEV require AppSettings.Settings matching DevAppSettings.DevSettings on (file.dir) ",
            "message \"Missing dev settings in '{file.dir}'.\"",
        ),
    );

    ws.write("svc-a/appsettings.json", "{}");
    ws.write("svc-a/appsettings.Development.json", "{}");
    ws.write("svc-b/appsettings.json", "{}");

    // Act.
    let output = ws.run_analyze("rules.rspot");

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(stdout.contains("Analyzed 3 file(s): 0 error(s), 1 warning(s), 0 info - Analysis took "));
}

#[test]
fn analyze_group_by_diagnostic_groups_findings_under_rule_header() {
    // Arrange.
    let ws = TempWorkspace::new("group_by_diag");

    ws.write(
        "rules.rspot",
        r#"
source txt from "**/*.txt" {
  warn NO_TODO forbid "TODO" message "Remove TODO."
}
"#,
    );
    ws.write("a.txt", "TODO");
    ws.write("b.txt", "TODO");

    // Act.
    let output = Command::new(env!("CARGO_BIN_EXE_rspot"))
        .args(["analyze", "--no-color", "--group-by", "diagnostic", "--show-snippets"])
        .arg(ws.root.join("rules.rspot"))
        .arg(&ws.root)
        .output()
        .unwrap();

    // Assert.
    let stdout = String::from_utf8(output.stdout).unwrap();

    assert!(stdout.contains(concat!(
        "[Warn] NO_TODO (2)\n\n  a.txt@1:1 - Remove TODO.\n\n    1 | TODO\n      | ^^^^\n\n",
        "  b.txt@1:1 - Remove TODO.\n\n    1 | TODO\n      | ^^^^"
    )));
}

#[test]
fn analyze_invalid_group_by_exits_with_failure() {
    // Arrange.
    let ws = TempWorkspace::new("bad_group_by");
    ws.write("rules.rspot", r#"source txt from "*.txt" {}"#);

    // Act.
    let output = Command::new(env!("CARGO_BIN_EXE_rspot"))
        .args(["analyze", "--no-color", "--group-by", "invalid"])
        .arg(ws.root.join("rules.rspot"))
        .arg(&ws.root)
        .output()
        .unwrap();

    // Assert.
    let stderr = String::from_utf8(output.stderr).unwrap();

    assert!(output.status.code() == Some(1) && stderr.contains("Invalid value for '--group-by': 'invalid'."));
}

#[test]
fn analyze_many_files_produces_deterministic_sorted_output() {
    // Arrange.
    let ws = TempWorkspace::new("parallel_det");
    ws.write(
        "rules.rspot",
        r#"
source txt from "**/*.txt" {
  fact Item match "item" name:str
  warn NO_TODO forbid "TODO" message "Remove TODO."
  error DUP_ITEM unique Item by (name) message "Duplicate '{name}'."
}
"#,
    );

    for idx in 0..32 {
        let name = if idx % 8 == 0 {
            "shared".to_string()
        } else {
            format!("item_{idx:02}")
        };

        let todo = if idx % 2 == 0 { "\nTODO" } else { "" };

        ws.write(
            &format!("sub_{}/f_{idx:02}.txt", idx % 4),
            &format!("item \"{name}\"{todo}"),
        );
    }

    // Act.
    let first = String::from_utf8(ws.run_analyze("rules.rspot").stdout).unwrap();
    let second = String::from_utf8(ws.run_analyze("rules.rspot").stdout).unwrap();
    let first_body = first.split(" - Analysis took ").next().unwrap();
    let second_body = second.split(" - Analysis took ").next().unwrap();

    // Assert.
    assert_eq!(first_body, second_body);
}

#[test]
fn analyze_no_cache_skips_creating_cache() {
    // Arrange.
    let ws = TempWorkspace::new("no_cache");

    ws.write("rules.rspot", r#"source txt from "*.txt" {}"#);
    ws.write("a.txt", "clean");

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--no-cache"]);

    // Assert.
    assert!(output.status.success() && !ws.root.join(".spot-cache").exists());
}

#[test]
fn analyze_no_cache_preserves_existing_entries() {
    // Arrange.
    let ws = TempWorkspace::new("bypass_cache");

    ws.write(
        "rules.rspot",
        r#"source txt from "*.txt" { error R forbid "TODO" message "Remove TODO." }"#,
    );

    ws.write("a.txt", "TODO");
    ws.run_analyze("rules.rspot");
    let entry = fs::read_dir(ws.root.join(".spot-cache"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();

    fs::write(&entry, b"corrupt").unwrap();

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--no-cache"]);

    // Assert.
    assert!(output.status.code() == Some(1) && fs::read(entry).unwrap() == b"corrupt");
}

#[test]
fn analyze_warm_cache_rechecks_joins_after_companion_removal() {
    // Arrange.
    let ws = TempWorkspace::new("cached_join");

    ws.write(
        "rules.rspot",
        concat!(
            "source App from \"*.app\" { fact Item match braces }\n",
            "source Doc from \"*.doc\" { fact Item match braces }\n",
            "error MISSING require App.Item matching Doc.Item on (file.dir) message \"Missing doc.\"",
        ),
    );

    ws.write("a.app", "{}");
    let doc = ws.write("a.doc", "{}");

    ws.run_analyze("rules.rspot");
    fs::remove_file(doc).unwrap();

    // Act.
    let output = ws.run_analyze("rules.rspot");

    // Assert.
    assert!(output.status.code() == Some(1) && String::from_utf8(output.stdout).unwrap().contains("MISSING"));
}

#[test]
fn analyze_warm_cache_rechecks_uniqueness_after_file_changes() {
    // Arrange.
    let ws = TempWorkspace::new("cached_unique");

    ws.write(
        "rules.rspot",
        concat!(
            "source txt from \"*.txt\" { fact Item match name:ident ",
            "error DUP unique Item by (name) message \"Duplicate.\" }",
        ),
    );

    ws.write("b.txt", "shared");
    ws.run_analyze("rules.rspot");
    ws.write("a.txt", "shared");

    // Act.
    let cached = ws.run_analyze("rules.rspot");
    let fresh = ws.run_analyze_with_flags("rules.rspot", &["--no-cache"]);
    let cached = String::from_utf8(cached.stdout).unwrap();
    let fresh = String::from_utf8(fresh.stdout).unwrap();

    // Assert.
    assert_eq!(
        cached.split(" - Analysis took ").next(),
        fresh.split(" - Analysis took ").next()
    );
}

#[test]
fn analyze_broad_glob_excludes_cache_entries() {
    // Arrange.
    let ws = TempWorkspace::new("cache_glob");

    ws.write(
        "rules.rspot",
        r#"source all from "**/*" { warn R forbid "TODO" message "Remove TODO." }"#,
    );
    ws.write("a.txt", "TODO");
    ws.run_analyze("rules.rspot");

    // Act.
    let output = ws.run_analyze("rules.rspot");

    // Assert.
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("Analyzed 2 file(s):")
    );
}

#[test]
fn analyze_no_color_renders_source_and_interpolated_explanation() {
    // Arrange.
    let ws = TempWorkspace::new("snippet_why");
    ws.write(
        "rules.rspot",
        concat!(
            "source txt from \"*.txt\" { error R forbid name:ident ",
            "message \"Remove {name}.\" why \"Finish {name}.\" }",
        ),
    );
    ws.write("a.txt", "\n  TODO later");

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--show-snippets"]);
    let stdout = String::from_utf8(output.stdout).unwrap();

    // Assert.
    assert!(!stdout.contains('\x1b') && stdout.contains("    2 |   TODO later\n      |   ^^^^\n    why: Finish TODO."));
}

#[test]
fn analyze_redirected_output_disables_ansi_automatically() {
    // Arrange.
    let ws = TempWorkspace::new("snippet_pipe");
    ws.write(
        "rules.rspot",
        r#"source txt from "*.txt" { warn R forbid "TODO" message "Remove TODO." why "Finish the work." }"#,
    );
    ws.write("a.txt", "TODO");

    // Act.
    let output = Command::new(env!("CARGO_BIN_EXE_rspot"))
        .args(["analyze", "--show-snippets"])
        .arg(ws.root.join("rules.rspot"))
        .arg(&ws.root)
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();

    // Assert.
    assert!(!stdout.contains('\x1b') && stdout.contains("    1 | TODO\n      | ^^^^\n    why: Finish the work."));
}

#[test]
fn analyze_default_output_omits_snippets_in_both_groupings() {
    // Arrange.
    let ws = TempWorkspace::new("snippets_default");
    ws.write(
        "rules.rspot",
        r#"source txt from "*.txt" { warn R forbid "TODO" message "Remove TODO." why "Finish the work." }"#,
    );
    ws.write("a.txt", "TODO");

    for grouping in ["file", "diagnostic"] {
        // Act.
        let output = ws.run_analyze_with_flags("rules.rspot", &["--group-by", grouping]);
        let stdout = String::from_utf8(output.stdout).unwrap();

        // Assert.
        assert!(
            stdout.contains("Remove TODO.")
                && !stdout.contains("1 | TODO")
                && !stdout.contains("^^^^")
                && !stdout.contains("why: Finish the work.")
        );
    }
}

fn report_workspace(name: &str, content: &str) -> TempWorkspace {
    let ws = TempWorkspace::new(name);
    ws.write(
        "rules.rspot",
        r#"source txt from "**/*.txt" {
  warn WARN forbid "TODO" message "é \"quote\"\\path\n\t" why "Because."
  error ERR forbid "TODO" "FIXME" message "Remove both."
  info INFO forbid "FIXME" message "Info."
}"#,
    );
    ws.write("nested/a #é.txt", content);
    ws
}

#[test]
fn analyze_json_findings_matches_report_snapshot() {
    // Arrange.
    let ws = report_workspace("json_report", "é TODO\r\nFIXME");

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--format", "json", "--show-snippets"]);

    // Assert.
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        include_str!("snapshots/analyze.json")
    );
}

#[test]
fn analyze_sarif_findings_matches_report_snapshot() {
    // Arrange.
    let ws = report_workspace("sarif_report", "é TODO\r\nFIXME");

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--format=sarif", "--group-by", "diagnostic"]);

    // Assert.
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        include_str!("snapshots/analyze.sarif.json").replace("{{version}}", rspot_core::version())
    );
}

#[test]
fn analyze_html_findings_emits_dashboard_without_terminal_banner() {
    // Arrange.
    let ws = report_workspace("html_report", "TODO");

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--format", "html", "--show-snippets"]);
    let report = String::from_utf8(output.stdout).unwrap();

    // Assert.
    assert!(
        report.starts_with("<!--")
            && report.contains("<!doctype html>")
            && report.contains("Import SARIF")
            && report.contains(r#""ruleId": "WARN""#)
            && !report.contains("Version:    ")
            && !report.contains('\u{1b}')
    );
}

#[test]
fn analyze_snippet_reports_enabled_embeds_source_context() {
    // Arrange.
    let ws = report_workspace("snippet_reports", "é TODO\r\nFIXME");
    let formats = ["sarif", "html"];
    // Act.
    let reports = formats.map(|format| {
        let output = ws.run_analyze_with_flags("rules.rspot", &["--format", format, "--show-snippets"]);
        String::from_utf8(output.stdout).unwrap()
    });
    // Assert.
    assert!(
        reports
            .iter()
            .all(|report| report.contains("contextRegion") && report.contains("é TODO\\r\\nFIXME"))
    );
}

#[test]
fn analyze_snippet_reports_disabled_omits_source_content() {
    // Arrange.
    let ws = report_workspace("without_snippets", "é TODO\r\nFIXME");
    let formats = ["sarif", "html"];
    // Act.
    let reports = formats.map(|format| {
        let output = ws.run_analyze_with_flags("rules.rspot", &["--format", format]);
        String::from_utf8(output.stdout).unwrap()
    });
    // Assert.
    assert!(
        reports
            .iter()
            .all(|report| !report.contains("\"contextRegion\"") && !report.contains("\"snippet\""))
    );
}

#[test]
fn analyze_sarif_and_html_tagged_rules_emit_rule_descriptor_tags() {
    // Arrange.
    let ws = TempWorkspace::new("tagged_reports");

    ws.write(
        "rules.rspot",
        r#"source txt from "*.txt" {
  error NO_EVAL forbid "eval" message "Avoid eval." tags "security", "ci"
}"#,
    );

    ws.write("a.txt", "eval");
    let formats = ["sarif", "html"];

    // Act.
    let reports = formats.map(|format| {
        let output = ws.run_analyze_with_flags("rules.rspot", &["--format", format]);

        String::from_utf8(output.stdout).unwrap()
    });

    // Assert.
    assert!(reports.iter().all(|report| {
        report.contains(r#""rules""#)
            && report.contains(r#""id": "NO_EVAL""#)
            && report.contains(r#""tags""#)
            && report.contains(r#""security""#)
            && report.contains(r#""ci""#)
    }));
}

#[test]
fn analyze_html_embeds_minimal_playground_bundles_for_reported_rules() {
    // Arrange.
    let ws = TempWorkspace::new("html_playground_bundles");

    ws.write(
        "rules.rspot",
        r#"source js from "*.js" {
  error NO_EVAL forbid "eval" message "Avoid eval."
}"#,
    );

    ws.write("bad.js", "eval();");
    ws.write("clean.js", "const ok = 1;");

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--format", "html"]);
    let html = String::from_utf8(output.stdout).unwrap();

    // Assert.
    assert!(
        html.contains(r#"<script id="playground-data" type="application/json">"#)
            && html.contains("Export for playground")
            && html.contains(r#""NO_EVAL""#)
            && html.contains(r#""bad.js""#)
            && !html.contains(r#""clean.js""#)
    );
}

#[test]
fn analyze_machine_formats_clean_file_matches_empty_snapshots() {
    // Arrange.
    let ws = report_workspace("clean_report", "clean");
    let formats = ["json", "sarif"];

    // Act.
    let outputs = formats.map(|format| {
        let output = ws.run_analyze_with_flags("rules.rspot", &["--format", format]);

        String::from_utf8(output.stdout).unwrap()
    });

    // Assert.
    assert_eq!(
        outputs,
        [
            include_str!("snapshots/clean.json").to_string(),
            include_str!("snapshots/clean.sarif.json").replace("{{version}}", rspot_core::version())
        ]
    );
}

#[test]
fn analyze_machine_formats_error_findings_exits_with_failure() {
    // Arrange.
    let ws = report_workspace("report_error_exit", "TODO FIXME");
    let formats = ["json", "sarif", "html", "github"];

    // Act.
    let codes = formats.map(|format| {
        ws.run_analyze_with_flags("rules.rspot", &["--format", format])
            .status
            .code()
    });

    // Assert.
    assert_eq!(codes, [Some(1), Some(1), Some(1), Some(1)]);
}

#[test]
fn analyze_machine_formats_warning_findings_exits_with_success() {
    // Arrange.
    let ws = report_workspace("report_warn_exit", "TODO");
    let formats = ["json", "sarif", "html", "github"];

    // Act.
    let codes = formats.map(|format| {
        ws.run_analyze_with_flags("rules.rspot", &["--format", format])
            .status
            .code()
    });

    // Assert.
    assert_eq!(codes, [Some(0), Some(0), Some(0), Some(0)]);
}

#[test]
fn analyze_invalid_format_reports_expected_values() {
    // Arrange.
    let ws = report_workspace("report_invalid", "clean");

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--format", "xml"]);

    // Assert.
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("Invalid value for '--format': 'xml'. Expected 'text', 'json', 'sarif', 'html', or 'github'.")
    );
}

#[test]
fn analyze_machine_formats_invalid_definition_keeps_stdout_empty() {
    // Arrange.
    let ws = TempWorkspace::new("report_invalid_definition");

    ws.write("rules.rspot", "invalid");
    let formats = ["json", "sarif", "html", "github"];

    // Act.
    let outputs = formats.map(|format| ws.run_analyze_with_flags("rules.rspot", &["--format", format]).stdout);

    // Assert.
    assert_eq!(
        outputs,
        [Vec::<u8>::new(), Vec::<u8>::new(), Vec::<u8>::new(), Vec::<u8>::new()]
    );
}

#[test]
fn analyze_github_findings_emits_annotations_and_plain_summary() {
    // Arrange.
    let ws = report_workspace("github_report", "é TODO\r\nFIXME");

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--format", "github"]);
    let stdout = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<&str> = stdout.lines().collect();

    // Assert.
    assert!(
        output.status.code() == Some(1)
            && !stdout.contains("Version:    ")
            && !stdout.contains('\u{1b}')
            && lines.len() == 4
            && lines[0]
                == concat!(
                    "::warning file=nested/a #é.txt,line=1,endLine=1,title=WARN::",
                    "é \"quote\"\\path%0A\t%0ABecause."
                )
            && lines[1] == "::error file=nested/a #é.txt,line=1,endLine=2,title=ERR::Remove both."
            && lines[2] == "::notice file=nested/a #é.txt,line=2,endLine=2,title=INFO::Info."
            && lines[3].starts_with("Analyzed 1 file(s): 1 error(s), 1 warning(s), 1 info - Analysis took ")
    );
}

#[test]
fn analyze_github_clean_file_prints_only_summary() {
    // Arrange.
    let ws = report_workspace("github_clean", "clean");

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--format", "github"]);
    let stdout = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<&str> = stdout.lines().collect();

    // Assert.
    assert!(
        output.status.code() == Some(0)
            && !stdout.contains('\u{1b}')
            && lines.len() == 1
            && lines[0].starts_with("Analyzed 1 file(s): 0 error(s), 0 warning(s), 0 info - Analysis took ")
    );
}

#[test]
fn analyze_github_suppression_and_baseline_reports_both_counts() {
    // Arrange.
    let ws = TempWorkspace::new("github_counts");

    ws.write(
        "rules.rspot",
        r#"
source Code from "**/*.cs" {
  ignore comments "//"
  error NO_TODO forbid "TODO" message "Remove TODO."
  warn NO_FIXME forbid "FIXME" message "Remove FIXME."
}
"#,
    );
    ws.write("a.cs", "FIXME\n");
    let baseline_path = ws.root.join("baseline.json");
    let baseline_arg = baseline_path.to_str().unwrap();
    let write_out = ws.run_analyze_with_flags("rules.rspot", &["--no-cache", "--write-baseline", baseline_arg]);
    assert_eq!(write_out.status.code(), Some(0));
    ws.write("a.cs", "// spot:ignore NO_TODO\nTODO\nFIXME\n");

    // Act.
    let output = ws.run_analyze_with_flags(
        "rules.rspot",
        &["--no-cache", "--format", "github", "--baseline", baseline_arg],
    );
    let stdout = String::from_utf8(output.stdout).unwrap();

    // Assert.
    assert!(
        output.status.code() == Some(0)
            && stdout.starts_with(
                "Analyzed 1 file(s): 0 error(s), 0 warning(s), 0 info (1 suppressed, 1 baselined) - Analysis took "
            )
    );
}

#[test]
fn analyze_github_workspace_containing_target_prefixes_paths() {
    // Arrange.
    let ws = TempWorkspace::new("github_workspace_prefix");
    ws.write(
        "rules.rspot",
        r#"source cs from "**/*.cs" { warn NO_TODO forbid "TODO" message "Remove TODO." }"#,
    );

    ws.write("src/sub/a.cs", "TODO\n");
    let def_path = ws.root.join("rules.rspot");
    let target_dir = ws.root.join("src");

    // Act.
    let output = Command::new(env!("CARGO_BIN_EXE_rspot"))
        .env("GITHUB_WORKSPACE", &ws.root)
        .args(["analyze", "--format", "github", "--no-cache"])
        .arg(def_path)
        .arg(target_dir)
        .output()
        .unwrap();

    let stdout = String::from_utf8(output.stdout).unwrap();

    // Assert.
    assert!(stdout.starts_with("::warning file=src/sub/a.cs,line=1,endLine=1,title=NO_TODO::Remove TODO.\n"));
}

#[test]
fn analyze_github_workspace_outside_target_leaves_paths_unchanged() {
    // Arrange.
    let ws = TempWorkspace::new("github_workspace_outside");
    let other = TempWorkspace::new("github_workspace_other");

    ws.write(
        "rules.rspot",
        r#"source cs from "**/*.cs" { warn NO_TODO forbid "TODO" message "Remove TODO." }"#,
    );
    ws.write("src/a.cs", "TODO\n");
    let def_path = ws.root.join("rules.rspot");
    let target_dir = ws.root.join("src");

    // Act.
    let output = Command::new(env!("CARGO_BIN_EXE_rspot"))
        .env("GITHUB_WORKSPACE", &other.root)
        .args(["analyze", "--format", "github", "--no-cache"])
        .arg(def_path)
        .arg(target_dir)
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();

    // Assert.
    assert!(stdout.starts_with("::warning file=a.cs,line=1,endLine=1,title=NO_TODO::Remove TODO.\n"));
}

#[test]
fn analyze_github_workspace_equal_to_target_leaves_paths_unchanged() {
    // Arrange.
    let ws = TempWorkspace::new("github_workspace_equal");
    ws.write(
        "rules.rspot",
        r#"source cs from "**/*.cs" { warn NO_TODO forbid "TODO" message "Remove TODO." }"#,
    );

    ws.write("src/a.cs", "TODO\n");
    let def_path = ws.root.join("rules.rspot");

    // Act.
    let output = Command::new(env!("CARGO_BIN_EXE_rspot"))
        .env("GITHUB_WORKSPACE", &ws.root)
        .args(["analyze", "--format", "github", "--no-cache"])
        .arg(def_path)
        .arg(&ws.root)
        .output()
        .unwrap();

    let stdout = String::from_utf8(output.stdout).unwrap();

    // Assert.
    assert!(stdout.starts_with("::warning file=src/a.cs,line=1,endLine=1,title=NO_TODO::Remove TODO.\n"));
}

#[test]
fn analyze_explicit_text_format_preserves_summary() {
    // Arrange.
    let ws = report_workspace("report_text", "clean");

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--format", "text"]);

    // Assert.
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("Analyzed 1 file(s): 0 error(s), 0 warning(s), 0 info")
    );
}

#[test]
fn analyze_count_and_group_rules_report_both_violations() {
    // Arrange.
    let ws = TempWorkspace::new("count_and_group");

    ws.write(
        "rules.rspot",
        r#"
source Policy from "**/*.rego" {
  fact Package match "package" name:ident
  fact Allow match "allow" "if" body:braces {
    conditions = count(body, ident "==" (ident | int))
  }

  warn TOO_MANY_CONDITIONS
    for each a in Allow
    where a.conditions > 2
    message "Allow body has {a.conditions} conditions."
}

warn PACKAGE_NO_ALLOW
  group Policy.Package by (file.dir)
  where count(Policy.Allow) == 0
  message "Package '{file.dir}' has no allow rule."
"#,
    );
    ws.write("empty/a.rego", "package empty\n");
    ws.write("empty/b.rego", "package empty\n");
    ws.write("busy/a.rego", "package busy\nallow if { a == 1; b == 2; c == 3 }\n");

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--format", "text"]);
    let stdout = String::from_utf8(output.stdout).unwrap();

    // Assert.
    assert!(
        stdout.contains("TOO_MANY_CONDITIONS")
            && stdout.contains("Allow body has 3 conditions.")
            && stdout.contains("PACKAGE_NO_ALLOW")
            && stdout.contains("Package 'empty' has no allow rule.")
            && stdout.contains("0 error(s), 2 warning(s), 0 info")
    );
}

#[test]
fn analyze_chained_derive_left_join_reports_missing_and_legacy_services() {
    // Arrange.
    let ws = TempWorkspace::new("chained_derive");
    ws.write(
        "rules.rspot",
        r#"
source Routes from "**/*.routes" {
  fact Route match "route" path:ident handler:ident
}

source Handlers from "**/*.handlers" {
  fact Handler match "handler" name:ident service:ident
}

source Services from "**/*.services" {
  fact Service match "service" name:ident owner:ident
}

derive Flow.RouteHandler from Routes.Route
  join Handlers.Handler as h on (handler == name) {
    service = h.service
  }

derive Flow.RouteService from Flow.RouteHandler
  left join Services.Service as s on (service == name)

error BAD_ROUTE_SERVICE
  for each r in Flow.RouteService
  where !r.s.matched || r.s.owner == "legacy"
  message "Route '{r.path}' targets '{r.service}'."
"#,
    );

    ws.write(
        "api.routes",
        "route users GetUsers\nroute billing Charge\nroute health Ping\n",
    );

    ws.write(
        "api.handlers",
        "handler GetUsers UserSvc\nhandler Charge BillingSvc\nhandler Ping MissingSvc\n",
    );

    ws.write("api.services", "service UserSvc platform\nservice BillingSvc legacy\n");

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--format", "text"]);
    let stdout = String::from_utf8(output.stdout).unwrap();

    // Assert.
    assert!(
        !output.status.success()
            && stdout.contains("Route 'billing' targets 'BillingSvc'.")
            && stdout.contains("Route 'health' targets 'MissingSvc'.")
            && stdout.contains("2 error(s), 0 warning(s), 0 info")
    );
}

#[test]
fn analyze_cross_fact_computed_fields_reports_lookup_and_exists_findings() {
    // Arrange.
    let ws = TempWorkspace::new("cross_fact_computed");

    ws.write(
        "rules.rspot",
        r#"
source Routes from "**/*.routes" {
  fact Route match "route" path:ident handler:ident {
    service = lookup(matching Handlers.Handler on (handler == name), service)
    doc_count = count(matching Docs.Doc on (path))
    has_doc = exists matching Docs.Doc on (path)
    owner = lookup(matching Services.Service on (service == name), owner)
  }
  warn UNDOCUMENTED
    for each r in Route
    where !r.has_doc
    message "Route '{r.path}' has {r.doc_count} docs."
}
source Handlers from "**/*.handlers" {
  fact Handler match "handler" name:ident service:ident
}
source Services from "**/*.services" {
  fact Service match "service" name:ident owner:ident
}
source Docs from "**/*.docs" {
  fact Doc match "doc" path:ident
}
error LEGACY_ROUTE
  for each r in Routes.Route
  where r.owner == "legacy"
  message "Route '{r.path}' uses legacy service '{r.service}'."
"#,
    );

    ws.write("api.routes", "route users GetUsers\nroute billing Charge\n");
    ws.write("api.handlers", "handler GetUsers UserSvc\nhandler Charge BillingSvc\n");
    ws.write("api.services", "service UserSvc platform\nservice BillingSvc legacy\n");
    ws.write("api.docs", "doc users\n");

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--format", "text"]);
    let stdout = String::from_utf8(output.stdout).unwrap();

    // Assert.
    assert!(
        !output.status.success()
            && stdout.contains("Route 'billing' has 0 docs.")
            && stdout.contains("Route 'billing' uses legacy service 'BillingSvc'.")
            && stdout.contains("1 error(s), 1 warning(s), 0 info")
    );
}

#[test]
fn analyze_inline_suppression_silences_matching_findings_and_reports_count() {
    // Arrange.
    let ws = TempWorkspace::new("inline_suppress");

    ws.write(
        "rules.rspot",
        r#"
source Code from "**/*.cs" {
  ignore comments "//"
  ignore strings "\""
  error NO_TODO forbid "TODO" message "Remove TODO."
  warn NO_FIXME forbid "FIXME" message "Remove FIXME."
}
"#,
    );
    ws.write(
        "a.cs",
        concat!(
            "// spot:ignore NO_TODO -- tracked\n",
            "TODO\n",
            "FIXME // spot:ignore NO_FIXME\n",
            "TODO\n",
        ),
    );

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--no-cache"]);
    let stdout = String::from_utf8(output.stdout).unwrap();

    // Assert.
    assert!(
        output.status.code() == Some(1)
            && stdout.contains("Analyzed 1 file(s): 1 error(s), 0 warning(s), 0 info (2 suppressed)")
            && stdout.contains("[Error] NO_TODO (1)")
            && stdout.contains("a.cs@4:1")
            && !stdout.contains("NO_FIXME")
    );
}

#[test]
fn analyze_write_baseline_creates_file_and_exits_zero() {
    // Arrange.
    let ws = TempWorkspace::new("baseline_write");
    ws.write(
        "rules.rspot",
        r#"source txt from "**/*.txt" { error NO_TODO forbid "TODO" message "Remove TODO." }"#,
    );

    ws.write("a.txt", "TODO\n");
    let baseline_path = ws.root.join("baseline.json");
    let baseline_arg = baseline_path.to_str().unwrap();

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--no-cache", "--write-baseline", baseline_arg]);
    let stdout = String::from_utf8(output.stdout).unwrap();

    // Assert.
    assert!(
        output.status.code() == Some(0)
            && baseline_path.exists()
            && stdout.contains("Wrote baseline with 1 finding(s)")
    );
}

#[test]
fn analyze_baseline_suppresses_existing_and_flags_new_finding_after_line_shift() {
    // Arrange.
    let ws = TempWorkspace::new("baseline_filter");

    ws.write(
        "rules.rspot",
        r#"source txt from "**/*.txt" { error NO_TODO forbid "TODO" message "Remove TODO." }"#,
    );
    ws.write("a.txt", "TODO\n");
    let baseline_path = ws.root.join("baseline.json");
    let baseline_arg = baseline_path.to_str().unwrap();
    let write_out = ws.run_analyze_with_flags("rules.rspot", &["--no-cache", "--write-baseline", baseline_arg]);
    assert_eq!(write_out.status.code(), Some(0));

    ws.write("a.txt", "header\n\nTODO\n");
    let shifted = ws.run_analyze_with_flags("rules.rspot", &["--no-cache", "--baseline", baseline_arg]);
    let shifted_stdout = String::from_utf8(shifted.stdout).unwrap();
    assert_eq!(shifted.status.code(), Some(0));
    assert!(shifted_stdout.contains("0 error(s), 0 warning(s), 0 info (1 baselined)"));

    // Act.
    ws.write("a.txt", "header\n\nTODO\nTODO\n");
    let added = ws.run_analyze_with_flags("rules.rspot", &["--no-cache", "--baseline", baseline_arg]);
    let added_stdout = String::from_utf8(added.stdout).unwrap();

    // Assert.
    assert!(
        added.status.code() == Some(1)
            && added_stdout.contains("1 error(s), 0 warning(s), 0 info (1 baselined)")
            && added_stdout.contains("[Error] NO_TODO (1)")
            && added_stdout.contains("a.txt@4:1")
    );
}

#[test]
fn analyze_baseline_and_write_baseline_together_fails() {
    // Arrange.
    let ws = TempWorkspace::new("baseline_conflict");
    ws.write(
        "rules.rspot",
        r#"source txt from "**/*.txt" { error NO_TODO forbid "TODO" message "Remove TODO." }"#,
    );

    ws.write("a.txt", "TODO\n");

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--baseline", "b.json", "--write-baseline", "b.json"]);
    let stderr = String::from_utf8(output.stderr).unwrap();

    // Assert.
    assert!(output.status.code() == Some(1) && stderr.contains("Cannot combine '--baseline' and '--write-baseline'."));
}

#[test]
fn analyze_missing_baseline_file_exits_with_failure() {
    // Arrange.
    let ws = TempWorkspace::new("baseline_missing");

    ws.write(
        "rules.rspot",
        r#"source txt from "**/*.txt" { error NO_TODO forbid "TODO" message "Remove TODO." }"#,
    );
    ws.write("a.txt", "TODO\n");

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--baseline", "missing.json"]);
    let stderr = String::from_utf8(output.stderr).unwrap();

    // Assert.
    assert!(output.status.code() == Some(1) && stderr.contains("Cannot read baseline 'missing.json'"));
}

#[test]
fn analyze_select_tag_and_ignore_filter_findings_and_exit_code() {
    // Arrange.
    let ws = TempWorkspace::new("cli_select_ignore");
    ws.write(
        "rules.rspot",
        r#"
source txt from "**/*.txt" {
  error SEC_ONE forbid "eval" message "Avoid eval." tags "security"
  error SEC_TWO forbid "exec" message "Avoid exec." tags "security"
  warn STYLE_ONE forbid "TODO" message "Remove TODO." tags "style"
}
"#,
    );

    ws.write("a.txt", "eval\nexec\nTODO\n");

    // Act.
    let output = ws.run_analyze_with_flags(
        "rules.rspot",
        &["--no-cache", "--select", "tag:security", "--ignore", "SEC_TWO"],
    );

    let stdout = String::from_utf8(output.stdout).unwrap();

    // Assert.
    assert!(
        output.status.code() == Some(1)
            && stdout.contains("SEC_ONE")
            && !stdout.contains("SEC_TWO")
            && !stdout.contains("STYLE_ONE")
    );
}

#[test]
fn analyze_severity_filter_skips_lower_findings() {
    // Arrange.
    let ws = TempWorkspace::new("cli_severity");

    ws.write(
        "rules.rspot",
        r#"
source txt from "**/*.txt" {
  info NOTE forbid "note" message "Note."
  warn WARN forbid "warn" message "Warn."
  error ERR forbid "err" message "Err."
}
"#,
    );
    ws.write("a.txt", "note\nwarn\nerr\n");

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--no-cache", "--severity", "warn"]);
    let stdout = String::from_utf8(output.stdout).unwrap();

    // Assert.
    assert!(
        output.status.code() == Some(1)
            && stdout.contains("1 error(s), 1 warning(s), 0 info")
            && !stdout.contains("NOTE")
    );
}

#[test]
fn analyze_ignore_only_error_exits_zero() {
    // Arrange.
    let ws = TempWorkspace::new("cli_ignore_exit");
    ws.write(
        "rules.rspot",
        r#"
source txt from "**/*.txt" {
  error NO_TODO forbid "TODO" message "Remove TODO."
  warn NO_FIXME forbid "FIXME" message "Remove FIXME."
}
"#,
    );

    ws.write("a.txt", "TODO\nFIXME\n");

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--no-cache", "--ignore", "NO_TODO"]);
    let stdout = String::from_utf8(output.stdout).unwrap();

    // Assert.
    assert!(
        output.status.code() == Some(0)
            && stdout.contains("0 error(s), 1 warning(s), 0 info")
            && stdout.contains("NO_FIXME")
    );
}

#[test]
fn analyze_comment_ending_with_multibyte_char_reports_warning() {
    // Arrange.
    let ws = TempWorkspace::new("cli_multibyte_comment");

    ws.write(
        "rules.rspot",
        r#"
source S from "**/*.cs" {
  preset csharp
  warn R forbid "BAD" message "x"
}
"#,
    );
    ws.write("src/a.cs", "BAD\n// a —\nint x;\n");

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--no-cache"]);
    let stdout = String::from_utf8(output.stdout).unwrap();

    // Assert.
    assert!(
        output.status.code() == Some(0) && stdout.contains("0 error(s), 1 warning(s), 0 info") && stdout.contains("R")
    );
}

#[test]
fn analyze_resolve_path_joins_parent_reference_and_root_file_to_target() {
    // Arrange.
    let ws = TempWorkspace::new("cli_resolve_path_join");
    ws.write(
        "rules.rspot",
        r#"
source Files from "**/*.t" {
  fact File match "module" name:ident
  fact Ref match "source" "=" path:str {
    target = path.unquote().resolvePath(file.dir)
  }
}

derive Links.Resolved from Files.Ref
  left join Files.File as target_file on (target == file.path)

error MISSING_MODULE
  for each r in Links.Resolved
  where !r.target_file.matched
  message "Missing module '{r.target}' referenced from '{r.file.path}'."
"#,
    );

    ws.write("x/mods/m.t", "module m\n");
    ws.write("x/y/app.t", "source = \"../mods/m.t\"\n");
    ws.write("root.t", "source = \"./x/mods/m.t\"\n");

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--no-cache"]);
    let stdout = String::from_utf8(output.stdout).unwrap();

    // Assert.
    assert!(output.status.code() == Some(0) && stdout.contains("0 error(s), 0 warning(s), 0 info"));
}

#[test]
fn analyze_resolve_path_flags_missing_and_escaping_targets() {
    // Arrange.
    let ws = TempWorkspace::new("cli_resolve_path_missing");

    ws.write(
        "rules.rspot",
        r#"
source Files from "**/*.t" {
  fact File match "module" name:ident
  fact Ref match "source" "=" path:str {
    target = path.unquote().resolvePath(file.dir)
  }
}

derive Links.Resolved from Files.Ref
  left join Files.File as target_file on (target == file.path)

error MISSING_MODULE
  for each r in Links.Resolved
  where !r.target_file.matched
  message "Missing '{r.target}'."
"#,
    );
    ws.write("m.t", "module root_m\n");
    ws.write(
        "x/y/app.t",
        "source = \"../mods/missing.t\"\nsource = \"../../../m.t\"\n",
    );

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--no-cache"]);
    let stdout = String::from_utf8(output.stdout).unwrap();

    // Assert.
    assert!(
        output.status.code() == Some(1)
            && stdout.contains("2 error(s), 0 warning(s), 0 info")
            && stdout.contains("Missing 'x/mods/missing.t'.")
            && stdout.contains("Missing '../m.t'.")
    );
}

#[test]
fn analyze_resolve_path_in_where_clause_accepts_base_expression() {
    // Arrange.
    let ws = TempWorkspace::new("cli_resolve_path_where");
    ws.write(
        "rules.rspot",
        r#"
source Files from "**/*.t" {
  fact Ref match "source" "=" path:str
  warn EXTERNAL_REF
    for each r in Ref
    where r.path.unquote().resolvePath(r.file.dir).startsWith("../")
    message "Reference '{r.path.unquote()}' escapes root."
}
"#,
    );

    ws.write("x/app.t", "source = \"../ok.t\"\nsource = \"../../escape.t\"\n");

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--no-cache"]);
    let stdout = String::from_utf8(output.stdout).unwrap();

    // Assert.
    assert!(
        output.status.code() == Some(0)
            && stdout.contains("0 error(s), 1 warning(s), 0 info")
            && stdout.contains("Reference '../../escape.t' escapes root.")
    );
}

#[test]
fn analyze_resolve_path_in_template_rejects_non_literal_base_arg() {
    // Arrange.
    let ws = TempWorkspace::new("cli_resolve_path_template_err");

    ws.write(
        "rules.rspot",
        r#"
source Files from "**/*.t" {
  fact Ref match "source" "=" path:str
  warn R
    for each r in Ref
    message "{r.path.resolvePath(r.file.dir)}"
}
"#,
    );
    ws.write("app.t", "source = \"a.t\"\n");

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--no-cache"]);
    let stderr = String::from_utf8(output.stderr).unwrap();

    // Assert.
    assert!(output.status.code() == Some(1) && stderr.contains("must be a quoted string or an integer"));
}

#[test]
fn analyze_per_file_fact_satisfies_require_join_with_empty_companion() {
    // Arrange.
    let ws = TempWorkspace::new("cli_per_file_join");
    ws.write(
        "rules.rspot",
        r#"
source Code from "**/*.rs" {
  fact File per file
}
source Readme from "**/README.md" {
  fact File per file
}

error MISSING_README
  require Code.File matching Readme.File on (file.dir)
  message "Directory '{file.dir}' is missing README.md."
"#,
    );

    ws.write("ok/lib.rs", "");
    ws.write("ok/README.md", "");
    ws.write("missing/lib.rs", "");

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--no-cache"]);
    let stdout = String::from_utf8(output.stdout).unwrap();

    // Assert.
    assert!(
        output.status.code() == Some(1)
            && stdout.contains("1 error(s), 0 warning(s), 0 info")
            && stdout.contains("Directory 'missing' is missing README.md.")
    );
}

#[test]
fn analyze_per_file_fact_works_with_warm_cache_on_empty_files() {
    // Arrange.
    let ws = TempWorkspace::new("cli_per_file_cache");

    ws.write(
        "rules.rspot",
        r#"
source Docs from "**/*.md" {
  fact File per file {
    is_empty_rule = file.ext == "md"
  }
  warn MARK for each f in File where f.is_empty_rule message "Found {f.file.path}."
}
"#,
    );
    ws.write("a.md", "");
    ws.write("b.md", "");

    // Act.
    let cold = ws.run_analyze_with_flags("rules.rspot", &[]);
    let warm = ws.run_analyze_with_flags("rules.rspot", &[]);
    let cold_out = String::from_utf8(cold.stdout).unwrap();
    let warm_out = String::from_utf8(warm.stdout).unwrap();

    // Assert.
    assert!(
        cold.status.code() == Some(0)
            && warm.status.code() == Some(0)
            && cold_out.contains("0 error(s), 2 warning(s), 0 info")
            && warm_out.contains("0 error(s), 2 warning(s), 0 info")
            && ws.root.join(".spot-cache").is_dir()
    );
}

#[test]
fn analyze_per_file_fact_works_in_derive_group_unique_and_cross_fact() {
    // Arrange.
    let ws = TempWorkspace::new("cli_per_file_all_rules");
    ws.write(
        "rules.rspot",
        r#"
source Code from "**/*.rs" {
  fact File per file {
    sibling_docs = count(matching Readme.File on (file.dir))
  }
  warn DUP_DIR unique File by (file.dir) message "Multiple rs files in '{file.dir}'."
}
source Readme from "**/README.md" {
  fact File per file
}

derive Summary.WithReadme from Code.File
  left join Readme.File as r on (file.dir)

warn TOO_MANY_RS
  group Code.File by (file.dir)
  where count() > 1
  message "Dir '{file.dir}' has {count} rs files."

warn NO_SIBLING_DOC
  for each f in Summary.WithReadme
  where !f.r.matched && f.sibling_docs == 0
  message "No readme next to '{f.file.path}'."
"#,
    );

    ws.write("a/one.rs", "");
    ws.write("a/two.rs", "");
    ws.write("b/only.rs", "");
    ws.write("b/README.md", "");

    // Act.
    let output = ws.run_analyze_with_flags("rules.rspot", &["--no-cache"]);
    let stdout = String::from_utf8(output.stdout).unwrap();

    // Assert.
    assert!(
        output.status.code() == Some(0)
            && stdout.contains("Multiple rs files in 'a'.")
            && stdout.contains("Dir 'a' has 2 rs files.")
            && stdout.contains("No readme next to 'a/one.rs'.")
            && stdout.contains("No readme next to 'a/two.rs'.")
            && !stdout.contains("b/only.rs")
    );
}

#[test]
fn analyze_per_file_fact_empty_file_renders_all_output_formats() {
    // Arrange.
    let ws = TempWorkspace::new("cli_per_file_formats");

    ws.write(
        "rules.rspot",
        r#"
source Docs from "**/*.md" {
  fact File per file
  error EMPTY_DOC for each f in File message "Empty doc '{f.file.path}'."
}
"#,
    );
    ws.write("empty.md", "");

    // Act.
    let text = ws.run_analyze_with_flags("rules.rspot", &["--no-cache", "--no-color", "--show-snippets"]);
    let json = ws.run_analyze_with_flags("rules.rspot", &["--no-cache", "--format", "json"]);
    let sarif = ws.run_analyze_with_flags("rules.rspot", &["--no-cache", "--format", "sarif", "--show-snippets"]);
    let html = ws.run_analyze_with_flags("rules.rspot", &["--no-cache", "--format", "html", "--show-snippets"]);
    let github = ws.run_analyze_with_flags("rules.rspot", &["--no-cache", "--format", "github"]);

    let text_out = String::from_utf8(text.stdout).unwrap();
    let json_out = String::from_utf8(json.stdout).unwrap();
    let sarif_out = String::from_utf8(sarif.stdout).unwrap();
    let html_out = String::from_utf8(html.stdout).unwrap();
    let github_out = String::from_utf8(github.stdout).unwrap();

    // Assert.
    assert!(text.status.code() == Some(1), "text status: {:?}", text.status);
    assert!(text_out.contains("1 | \n      | ^"), "text_out:\n{text_out:?}");
    assert!(json.status.code() == Some(1) && json_out.contains(r#""start": 0"#) && json_out.contains(r#""end": 0"#));
    assert!(json_out.contains(r#""startLine": 1"#), "json_out:\n{json_out}");
    assert!(
        sarif.status.code() == Some(1) && sarif_out.contains(r#""text": """#) && !sarif_out.contains("contextRegion")
    );
    assert!(html.status.code() == Some(1) && html_out.to_ascii_lowercase().contains("<!doctype html>"));
    assert!(
        github.status.code() == Some(1)
            && github_out.contains("::error file=empty.md,line=1,endLine=1,title=EMPTY_DOC::Empty doc 'empty.md'.")
    );
}

#[test]
fn analyze_require_any_renders_repository_findings_in_all_formats() {
    // Arrange.
    let ws = TempWorkspace::new("cli_require_any_formats");
    ws.write(
        "rules.rspot",
        r#"
source License from "**/LICENSE" {
  fact File per file
}
error MISSING_LICENSE
  require any License.File
  message "The repository has no LICENSE file."
  why "Include a license."
  tags "compliance"
"#,
    );

    ws.write("README.md", "hello\n");

    // Act.
    let text = ws.run_analyze_with_flags(
        "rules.rspot",
        &["--no-cache", "--no-color", "--group-by", "file", "--show-snippets"],
    );
    let diag_text = ws.run_analyze_with_flags("rules.rspot", &["--no-cache", "--no-color", "--group-by", "diagnostic"]);
    let json = ws.run_analyze_with_flags("rules.rspot", &["--no-cache", "--format", "json"]);
    let sarif = ws.run_analyze_with_flags("rules.rspot", &["--no-cache", "--format", "sarif"]);
    let html = ws.run_analyze_with_flags("rules.rspot", &["--no-cache", "--format", "html"]);
    let github = ws.run_analyze_with_flags("rules.rspot", &["--no-cache", "--format", "github"]);

    let text_out = String::from_utf8(text.stdout).unwrap();
    let diag_out = String::from_utf8(diag_text.stdout).unwrap();
    let json_out = String::from_utf8(json.stdout).unwrap();
    let sarif_out = String::from_utf8(sarif.stdout).unwrap();
    let html_out = String::from_utf8(html.stdout).unwrap();
    let github_out = String::from_utf8(github.stdout).unwrap();

    // Assert.
    assert!(text.status.code() == Some(1) && text_out.contains("Repository (1)"));
    assert!(
        diag_text.status.code() == Some(1) && diag_out.contains("Repository - The repository has no LICENSE file.")
    );

    assert!(
        json.status.code() == Some(1)
            && json_out.contains(r#""path": null"#)
            && json_out.contains(r#""span": null"#)
            && json_out.contains(r#""startLine": null"#)
    );

    assert!(sarif.status.code() == Some(1) && !sarif_out.contains(r#""locations""#));
    assert!(html.status.code() == Some(1) && html_out.contains("Repository"));
    assert!(
        github.status.code() == Some(1)
            && github_out
                .contains("::error title=MISSING_LICENSE::The repository has no LICENSE file.%0AInclude a license.")
            && !github_out.contains("file=")
    );
}

#[test]
fn analyze_require_any_supports_empty_file_baseline_and_filters() {
    // Arrange.
    let ws = TempWorkspace::new("cli_require_any_baseline");

    ws.write(
        "rules.rspot",
        r#"
source License from "**/LICENSE" {
  fact File per file
}
error MISSING_LICENSE
  require any License.File
  message "No LICENSE."
  tags "compliance"
"#,
    );

    ws.write("notes.txt", "hi\n");
    let baseline = ws.root.join("baseline.json");
    let baseline_str = baseline.to_string_lossy().to_string();

    // Act.
    let write_out = ws.run_analyze_with_flags("rules.rspot", &["--no-cache", "--write-baseline", &baseline_str]);
    let base_out = ws.run_analyze_with_flags("rules.rspot", &["--no-cache", "--baseline", &baseline_str]);
    let ignore_out = ws.run_analyze_with_flags("rules.rspot", &["--no-cache", "--ignore", "tag:compliance"]);
    let select_out = ws.run_analyze_with_flags("rules.rspot", &["--no-cache", "--select", "tag:compliance"]);

    ws.write("LICENSE", "");
    let present_out = ws.run_analyze_with_flags("rules.rspot", &["--no-cache"]);

    // Assert.
    assert!(write_out.status.code() == Some(0) && baseline.is_file());
    assert!(base_out.status.code() == Some(0) && String::from_utf8(base_out.stdout).unwrap().contains("1 baselined"));
    assert!(ignore_out.status.code() == Some(0));
    assert!(select_out.status.code() == Some(1));
    assert!(
        present_out.status.code() == Some(0)
            && String::from_utf8(present_out.stdout)
                .unwrap()
                .contains("0 error(s), 0 warning(s), 0 info")
    );
}

#[test]
fn analyze_without_fix_flag_leaves_file_unchanged_and_marks_html_pill() {
    // Arrange.
    let ws = TempWorkspace::new("fix_default_readonly");

    ws.write(
        "rules.rspot",
        r#"
source s from "**/*.s" {
  error USE_MAP_GET forbid "Get" message "Use MapGet." fix "MapGet"
}
"#,
    );
    ws.write("app.s", "app.Get();\n");

    // Act.
    let out = ws.run_analyze_with_flags("rules.rspot", &["--format", "html"]);
    let html = String::from_utf8(out.stdout).unwrap();
    let content = fs::read_to_string(ws.root.join("app.s")).unwrap();

    // Assert.
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(content, "app.Get();\n");
    assert!(html.contains(r#""fixes":"#) && html.contains("fix available"));
}

#[test]
fn analyze_with_fix_flag_updates_file_and_reports_clean_exit() {
    // Arrange.
    let ws = TempWorkspace::new("fix_apply");
    ws.write(
        "rules.rspot",
        r#"
source s from "**/*.s" {
  error USE_MAP_GET forbid "Get" message "Use MapGet." fix "MapGet"
}
"#,
    );

    ws.write("app.s", "app.Get();\n");

    // Act.
    let out = ws.run_analyze_with_flags("rules.rspot", &["--fix", "--no-color"]);
    let stdout = String::from_utf8(out.stdout).unwrap();
    let content = fs::read_to_string(ws.root.join("app.s")).unwrap();

    // Assert.
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(content, "app.MapGet();\n");
    assert!(stdout.contains("Fixed 1 issue(s) in 1 file(s)."));
}

#[test]
fn analyze_with_fix_and_html_omits_fixes_even_when_cycle_remains() {
    // Arrange.
    let ws = TempWorkspace::new("fix_cycle_html");

    ws.write(
        "rules.rspot",
        r#"
source s from "**/*.s" {
  warn A_TO_B forbid "a" message "m" fix "b"
  warn B_TO_A forbid "b" message "m" fix "a"
}
"#,
    );
    ws.write("app.s", "a\n");

    // Act.
    let out = ws.run_analyze_with_flags("rules.rspot", &["--fix", "--format", "html"]);
    let html = String::from_utf8(out.stdout).unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    let content = fs::read_to_string(ws.root.join("app.s")).unwrap();

    // Assert.
    assert_eq!(content, "a\n");
    assert!(stderr.contains("cycle detected") && stderr.contains("A_TO_B") && stderr.contains("B_TO_A"));
    assert!(!html.contains(r#""fixes":"#));
}

#[test]
fn analyze_with_fix_and_ignore_skips_ignored_rule() {
    // Arrange.
    let ws = TempWorkspace::new("fix_ignore");
    ws.write(
        "rules.rspot",
        r#"
source s from "**/*.s" {
  warn FIRST forbid "a" message "m" fix "A"
  warn SECOND forbid "b" message "m" fix "B"
}
"#,
    );

    ws.write("app.s", "a b\n");

    // Act.
    let out = ws.run_analyze_with_flags("rules.rspot", &["--fix", "--ignore", "FIRST"]);
    let content = fs::read_to_string(ws.root.join("app.s")).unwrap();

    // Assert.
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(content, "a B\n");
}

#[test]
fn analyze_with_fix_and_write_baseline_fails() {
    // Arrange.
    let ws = TempWorkspace::new("fix_baseline_conflict");

    ws.write("rules.rspot", r#"source s from "**/*.s" {}"#);
    let baseline = ws.root.join("b.json");
    let baseline_str = baseline.to_string_lossy().to_string();

    // Act.
    let out = ws.run_analyze_with_flags("rules.rspot", &["--fix", "--write-baseline", &baseline_str]);
    let stderr = String::from_utf8(out.stderr).unwrap();

    // Assert.
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr.contains("Cannot combine '--fix' and '--write-baseline'."));
}

#[test]
fn analyze_with_fix_and_warm_cache_updates_only_fixable_file_and_keeps_findings() {
    // Arrange.
    let ws = TempWorkspace::new("fix_warm_cache");

    ws.write(
        "rules.rspot",
        r#"
source s from "**/*.s" {
  warn OLD_NAME forbid "Get" message "Use MapGet." fix "MapGet"
  warn MANUAL_TODO forbid "TODO" message "Resolve TODO."
}
"#,
    );

    ws.write("clean.s", "ok();\n");
    ws.write("manual.s", "TODO\n");
    ws.write("fixable.s", "Get();\n");
    let warm = ws.run_analyze_with_flags("rules.rspot", &["--no-color"]);

    assert_eq!(warm.status.code(), Some(0));

    // Act.
    let fixed = ws.run_analyze_with_flags("rules.rspot", &["--fix", "--no-color"]);
    let fixed_stdout = String::from_utf8(fixed.stdout).unwrap();
    let second = ws.run_analyze_with_flags("rules.rspot", &["--fix", "--no-color"]);
    let second_stdout = String::from_utf8(second.stdout).unwrap();

    // Assert.
    assert_eq!(fixed.status.code(), Some(0));
    assert_eq!(fs::read_to_string(ws.root.join("clean.s")).unwrap(), "ok();\n");
    assert_eq!(fs::read_to_string(ws.root.join("manual.s")).unwrap(), "TODO\n");
    assert_eq!(fs::read_to_string(ws.root.join("fixable.s")).unwrap(), "MapGet();\n");
    assert!(
        fixed_stdout.contains("MANUAL_TODO")
            && !fixed_stdout.contains("OLD_NAME")
            && fixed_stdout.contains("Fixed 1 issue(s) in 1 file(s).")
    );

    assert!(second_stdout.contains("MANUAL_TODO") && !second_stdout.contains("Fixed "));
}

#[test]
fn analyze_with_fix_on_many_files_applies_fixes_deterministically() {
    // Arrange.
    let ws = TempWorkspace::new("fix_parallel_batch");

    ws.write(
        "rules.rspot",
        r#"
source s from "**/*.s" {
  error USE_MAP_GET forbid "Get" message "Use MapGet." fix "MapGet"
}
"#,
    );
    for idx in 0..20 {
        let content = if idx % 2 == 0 { "Get();\n" } else { "ok();\n" };
        ws.write(&format!("f{idx:02}.s"), content);
    }

    // Act.
    let out = ws.run_analyze_with_flags("rules.rspot", &["--fix", "--no-color"]);
    let stdout = String::from_utf8(out.stdout).unwrap();

    // Assert.
    assert_eq!(out.status.code(), Some(0));
    assert!(stdout.contains("Fixed 10 issue(s) in 10 file(s)."));
    for idx in 0..20 {
        let expected = if idx % 2 == 0 { "MapGet();\n" } else { "ok();\n" };
        assert_eq!(fs::read_to_string(ws.root.join(format!("f{idx:02}.s"))).unwrap(), expected);
    }
}

#[test]
fn analyze_with_fix_cycle_with_warm_cache_preserves_file_and_reports_diagnostic() {
    // Arrange.
    let ws = TempWorkspace::new("fix_cycle_warm_cache");

    ws.write(
        "rules.rspot",
        r#"
source s from "**/*.s" {
  warn A_TO_B forbid "a" message "m" fix "b"
  warn B_TO_A forbid "b" message "m" fix "a"
}
"#,
    );

    ws.write("app.s", "a\n");
    let warm = ws.run_analyze_with_flags("rules.rspot", &["--no-color"]);

    assert_eq!(warm.status.code(), Some(0));

    // Act.
    let out = ws.run_analyze_with_flags("rules.rspot", &["--fix", "--format", "json"]);
    let stdout = String::from_utf8(out.stdout).unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();

    // Assert.
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(fs::read_to_string(ws.root.join("app.s")).unwrap(), "a\n");
    assert!(stderr.contains("cycle detected") && stderr.contains("A_TO_B") && stderr.contains("B_TO_A"));
    assert!(stdout.contains(r#""ruleId": "A_TO_B""#) && !stdout.contains(r#""fixes":"#));
}
