// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Integration tests for `rspot plan` and extended visualization flags across CLI commands.
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(name: &str) -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("rspot_viz_{name}_{}_{id}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);

    fs::create_dir_all(&dir).unwrap();

    dir
}

fn rspot(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_rspot"))
        .args(args)
        .output()
        .expect("run rspot binary")
}

#[test]
fn plan_command_displays_presets_topological_order_and_dependencies() {
    // Arrange.
    let dir = temp_dir("plan");
    let def_path = dir.join("rules.rspot");

    fs::write(
        &def_path,
        r#"
source Code from "**/*.cs" {
  preset csharp
  fact Edge match from:ident "->" to:ident
}
derive Flow.Reach from Code.Edge
  transitive on (to == from) as end
  max depth 4
error CYCLE for each r in Flow.Reach where r.from == r.end.to message "cycle" why "Cycles tangle modules."
"#,
    )
    .unwrap();

    // Act.
    let out = rspot(&["plan", "--no-color", def_path.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let _ = fs::remove_dir_all(&dir);

    // Assert.
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert!(stdout.contains("1. Scan & extract"));
    assert!(stdout.contains("presets: csharp"));
    assert!(stdout.contains("Edge(from, to)"));
    assert!(stdout.contains("derive Flow.Reach from Code.Edge transitive on (to == from) as end max depth 4"));
    assert!(stdout.contains("why: Cycles tangle modules."));
    assert!(stdout.contains("Summary:"));
}

#[test]
fn plan_command_shows_names_keys_and_why_without_zero_noise() {
    // Arrange.
    let dir = temp_dir("plan_clean");
    let def_path = dir.join("rules.rspot");
    fs::write(
        &def_path,
        r#"
source Policy from "**/*.policy" {
  ignore comments "//"
  fact Import match "import" path:str "as" alias:ident
  fact Usage match alias:ident "." member:ident
  error DUP_IMPORT unique Import by (file.path, alias) message "dup" why "Aliases must be unique."
}
warn UNUSED_IMPORT
  require Policy.Import matching Policy.Usage on (file.path, alias)
  message "unused"
  why "Remove unused imports."
"#,
    )
    .unwrap();

    // Act.
    let out = rspot(&["plan", "--no-color", def_path.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let _ = fs::remove_dir_all(&dir);

    // Assert.
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert!(!stdout.contains("Definition files (load order)"));
    assert!(!stdout.contains("internal:"));
    assert!(!stdout.contains("0 string"));
    assert!(stdout.contains("DUP_IMPORT"));
    assert!(stdout.contains("by (file.path, alias)"));
    assert!(stdout.contains("on (file.path, alias)"));
    assert!(stdout.contains("why: Remove unused imports."));
}

#[test]
fn plan_command_verbose_includes_internal_ir_counts() {
    // Arrange.
    let dir = temp_dir("plan_verbose");
    let def_path = dir.join("rules.rspot");
    fs::write(
        &def_path,
        r#"source txt from "**/*.txt" { warn NO_TODO forbid "TODO" message "m" }"#,
    )
    .unwrap();

    // Act.
    let out = rspot(&["plan", "--no-color", "--verbose", def_path.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let _ = fs::remove_dir_all(&dir);

    // Assert.
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert!(stdout.contains("internal: 1 token(s), 0 pattern(s)"));
}

#[test]
fn tokenize_show_ignored_prints_skipped_comment_and_string() {
    // Arrange.
    let dir = temp_dir("tok_ign");
    let def_path = dir.join("rules.rspot");
    let input_path = dir.join("a.cs");
    fs::write(
        &def_path,
        r#"source cs from "**/*.cs" { preset csharp warn X forbid "bad" message "m" }"#,
    )
    .unwrap();
    fs::write(&input_path, "// note\n\"hi\" bad\n").unwrap();

    // Act.
    let out = rspot(&[
        "tokenize",
        "--no-color",
        "--show-ignored",
        def_path.to_str().unwrap(),
        input_path.to_str().unwrap(),
    ]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let _ = fs::remove_dir_all(&dir);

    // Assert.
    assert!(out.status.success());
    assert!(stdout.contains("ignored comment"));
    assert!(stdout.contains("ignored string"));
    assert!(stdout.contains("2 ignored span(s)"));
}

#[test]
fn inspect_directory_displays_transitive_derive_and_traces() {
    // Arrange.
    let dir = temp_dir("inspect_dir");
    let def_path = dir.join("rules.rspot");
    let src_dir = dir.join("src");

    fs::create_dir_all(&src_dir).unwrap();
    fs::write(
        &def_path,
        r#"
source Graph from "**/*.dep" {
  fact Edge match from:ident "->" to:ident
}
derive Flow.Cycles from Graph.Edge
  transitive on (to == from) as end
  where from == end.to
"#,
    )
    .unwrap();
    fs::write(src_dir.join("a.dep"), "A -> B\nB -> A\n").unwrap();

    // Act.
    let out = rspot(&[
        "inspect",
        "--no-color",
        "--fact",
        "Flow.Cycles",
        def_path.to_str().unwrap(),
        src_dir.to_str().unwrap(),
    ]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let _ = fs::remove_dir_all(&dir);

    // Assert.
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert!(stdout.contains("Source Flow:"));
    assert!(stdout.contains("Cycles"));
    assert!(stdout.contains("depth: 2"));
}

#[test]
fn analyze_show_suppressed_lists_ignored_finding_and_reason() {
    // Arrange.
    let dir = temp_dir("suppressed");
    let def_path = dir.join("rules.rspot");
    let src_dir = dir.join("src");
    fs::create_dir_all(&src_dir).unwrap();
    fs::write(
        &def_path,
        r#"
source txt from "**/*.txt" {
  ignore comments "//"
  warn NO_TODO forbid "TODO" message "Remove TODO."
}
"#,
    )
    .unwrap();
    fs::write(src_dir.join("notes.txt"), "TODO // spot:ignore NO_TODO -- tracked #7\n").unwrap();

    // Act.
    let out = rspot(&[
        "analyze",
        "--no-color",
        "--no-cache",
        "--show-suppressed",
        def_path.to_str().unwrap(),
        src_dir.to_str().unwrap(),
    ]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let _ = fs::remove_dir_all(&dir);

    // Assert.
    assert!(out.status.success());
    assert!(stdout.contains("Suppressed findings"));
    assert!(stdout.contains("NO_TODO"));
    assert!(stdout.contains("tracked #7"));
}

#[test]
fn plan_command_displays_definitions_and_call_expansions() {
    // Arrange.
    let dir = temp_dir("plan_defines");
    let def_path = dir.join("rules.rspot");

    fs::write(
        &def_path,
        r#"
define component_name(text) = text.lower().replace(".", "_")
define is_banned(name) = name.startsWith("tmp_")

source Code from "**/*.cs" {
  fact Component per file {
    component = component_name(file.dir.last("/"))
  }
  warn NO_TMP forbid id:ident where is_banned(id) message "no tmp"
}
"#,
    )
    .unwrap();

    // Act.
    let out = rspot(&["plan", "--no-color", def_path.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let _ = fs::remove_dir_all(&dir);

    // Assert.
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert!(stdout.contains("Definitions"));
    assert!(stdout.contains(r#"component_name(text) = text.lower().replace(".", "_")"#));
    assert!(stdout.contains(concat!(
        "└── original (component): component_name(file.dir.last(\"/\"))\n",
        "    │           expands to:\n",
        "    │             component_name(file.dir.last(\"/\")) ->\n",
        "    │               file.dir\n",
        "    │                 .last(\"/\")\n",
        "    │                 .lower()\n",
        "    │                 .replace(\".\", \"_\")\n",
        "    │\n",
        "    │           expand result:\n",
        "    │             file.dir\n",
        "    │               .last(\"/\")\n",
        "    │               .lower()\n",
        "    │               .replace(\".\", \"_\")"
    )), "unexpected stdout:\n{stdout}");
    assert!(stdout.contains(concat!(
        "└── original:      is_banned(id)\n",
        "                expands to:    is_banned(id) -> id.startsWith(\"tmp_\")\n",
        "                expand result: id.startsWith(\"tmp_\")"
    )), "unexpected stdout:\n{stdout}");
    assert!(stdout.contains("2 definitions"));
}

#[test]
fn plan_command_displays_file_sets_and_resolved_source_globs() {
    // Arrange.
    let dir = temp_dir("plan_file_sets");
    let def_path = dir.join("rules.rspot");
    fs::write(
        &def_path,
        r#"
files ProductionCode = "**/*.cs" excluding "**/*Tests/**", "**/*.Tests.*/**", "**/obj/**", "**/bin/**"
source Api from ProductionCode excluding "**/Generated/**" {
  warn NO_TODO forbid "TODO" message "no todo"
}
"#,
    )
    .unwrap();

    // Act.
    let out = rspot(&["plan", "--no-color", def_path.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let _ = fs::remove_dir_all(&dir);

    // Assert.
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert!(stdout.contains("File sets"));
    assert!(stdout.contains("ProductionCode = **/*.cs excluding **/*Tests/**, **/*.Tests.*/**, **/obj/**, **/bin/**"));
    assert!(stdout.contains("from file set: ProductionCode"));
    assert!(stdout.contains("excluding: **/*Tests/**, **/*.Tests.*/**, **/obj/**, **/bin/**, **/Generated/**"));
    assert!(stdout.contains("1 file set"));
}

#[test]
fn plan_command_displays_shared_patterns() {
    // Arrange.
    let dir = temp_dir("plan_shared_patterns");
    let def_path = dir.join("rules.rspot");
    fs::write(
        &def_path,
        r#"
pattern qual = ident ("." ident)*
source Api from "**/*.cs" {
  warn NO_QUAL forbid qual message "no qual"
}
"#,
    )
    .unwrap();

    // Act.
    let out = rspot(&["plan", "--no-color", def_path.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let _ = fs::remove_dir_all(&dir);

    // Assert.
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert!(stdout.contains("Patterns"));
    assert!(stdout.contains(r#"qual = ident ("." ident)*"#));
    assert!(stdout.contains("1 pattern"));
}

#[test]
fn plan_command_omits_fix_clauses_for_forbid_rules() {
    // Arrange.
    let dir = temp_dir("plan_fix");
    let def_path = dir.join("rules.rspot");
    fs::write(
        &def_path,
        r#"
source Api from "**/*.api" {
  info BLANK_LINE_BEFORE_RULE
    forbid nl:newline kw:"rule"
    report kw
    message "Add a blank line before 'rule'."
    why "Separate top-level rules."
    fix after nl "\n"
    tags "style"
}
"#,
    )
    .unwrap();

    // Act.
    let out = rspot(&["plan", "--no-color", def_path.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let _ = fs::remove_dir_all(&dir);

    // Assert.
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert!(stdout.contains("why: Separate top-level rules."));
    assert!(!stdout.contains("fix:"));
}

#[test]
fn analyze_command_applies_file_set_and_source_exclusions() {
    // Arrange.
    let dir = temp_dir("analyze_file_sets");
    let def_path = dir.join("rules.rspot");
    let sample_dir = dir.join("sample");

    fs::create_dir_all(sample_dir.join("src")).unwrap();
    fs::create_dir_all(sample_dir.join("src/Generated")).unwrap();
    fs::create_dir_all(sample_dir.join("AppTests")).unwrap();
    fs::write(sample_dir.join("src/app.cs"), "// TODO live\n").unwrap();
    fs::write(sample_dir.join("src/Generated/gen.cs"), "// TODO gen\n").unwrap();
    fs::write(sample_dir.join("AppTests/test.cs"), "// TODO test\n").unwrap();
    fs::write(
        &def_path,
        r#"
files ProductionCode = "**/*.cs" excluding "**/*Tests/**"
source Api from ProductionCode excluding "**/Generated/**" {
  warn NO_TODO forbid "TODO" message "no todo"
}
"#,
    )
    .unwrap();

    // Act.
    let out = rspot(&[
        "analyze",
        "--no-cache",
        "--no-color",
        def_path.to_str().unwrap(),
        sample_dir.to_str().unwrap(),
    ]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let _ = fs::remove_dir_all(&dir);

    // Assert.
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert!(stdout.contains("src/app.cs"));
    assert!(!stdout.contains("Generated/gen.cs"));
    assert!(!stdout.contains("AppTests/test.cs"));
}
