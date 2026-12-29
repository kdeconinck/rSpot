// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Breaks down `app-code-suite` per-file evaluation cost into lexing, rules, facts, and `contains`.
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use rspot_core::{
    IgnoreRules, Interner, SourcePlan, SourceTable, evaluate_source_with_facts, extract_facts, lex_literals_ignoring,
    lower_source, parse_definition_file,
};

use rspot_output::{Column, Table};

const DEFAULT_FILES: usize = 3000;
const DEFAULT_RUNS: usize = 5;
const WARMUP_RUNS: usize = 1;

struct Config {
    files: usize,
    runs: usize,
}

struct BenchCase {
    name: &'static str,
    note: &'static str,
    median: Duration,
}

struct CompiledCase {
    name: &'static str,
    note: &'static str,
    plan: SourcePlan,
    include_facts: bool,
}

fn main() -> Result<(), String> {
    let config = parse_args(env::args().skip(1))?;
    let rules_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("..")
        .join("examples")
        .join("app-code-suite")
        .join("rules.rspot");

    let rules_text =
        fs::read_to_string(&rules_path).map_err(|err| format!("Cannot read '{}': {err}", rules_path.display()))?;

    let (sources, total_bytes) = build_csharp_sources(config.files);
    let full_plan = compile_plan(&rules_text)?;
    let no_str_tokens: Vec<_> = full_plan
        .tokens
        .iter()
        .filter(|def| !matches!(def.pattern, rspot_core::TokenPattern::Str))
        .cloned()
        .collect();

    let mut cases = Vec::new();

    cases.push(measure(
        "full evaluate_source",
        "all rules + Route + for each",
        config.runs,
        || {
            let mut diag_count = 0usize;
            let mut fact_count = 0usize;

            for file in sources.iter() {
                let out = evaluate_source_with_facts(&full_plan, file, true)
                    .map_err(|errs| format!("Eval failed: {} error(s).", errs.len()))?;

                diag_count += out.diagnostics.len();
                fact_count += out.facts.len();
            }

            Ok((diag_count, fact_count))
        },
    )?);
    let baseline = cases[0].median;

    cases.push(measure("lex (with str)", "1 pass, all tokens", config.runs, || {
        let ignore = ignore_rules(&full_plan);
        let mut tok_count = 0usize;

        for file in sources.iter() {
            tok_count += lex_literals_ignoring(file.text(), &full_plan.tokens, ignore).len();
        }

        Ok((tok_count, 0))
    })?);

    cases.push(measure(
        "lex (without str)",
        "1 pass, isolated tokens",
        config.runs,
        || {
            let ignore = ignore_rules(&full_plan);
            let mut tok_count = 0usize;

            for file in sources.iter() {
                tok_count += lex_literals_ignoring(file.text(), &no_str_tokens, ignore).len();
            }

            Ok((tok_count, 0))
        },
    )?);

    cases.push(measure(
        "lex (both passes)",
        "with str + without str",
        config.runs,
        || {
            let ignore = ignore_rules(&full_plan);
            let mut tok_count = 0usize;

            for file in sources.iter() {
                tok_count += lex_literals_ignoring(file.text(), &full_plan.tokens, ignore).len();
                tok_count += lex_literals_ignoring(file.text(), &no_str_tokens, ignore).len();
            }

            Ok((tok_count, 0))
        },
    )?);

    let sub_cases = [
        CompiledCase {
            name: "rule NO_RAW_OUTPUT",
            note: "lex(no str) + alternation + parens",
            plan: compile_plan(RULE_NO_RAW_OUTPUT)?,
            include_facts: false,
        },
        CompiledCase {
            name: "rule NO_DATETIME_NOW",
            note: "lex(no str) + literal seq",
            plan: compile_plan(RULE_NO_DATETIME_NOW)?,
            include_facts: false,
        },
        CompiledCase {
            name: "rule SUPPRESS_MISSING",
            note: "lex(str) + parens + contains",
            plan: compile_plan(RULE_SUPPRESS_MISSING)?,
            include_facts: false,
        },
        CompiledCase {
            name: "rule SUPPRESS_EMPTY",
            note: "lex(str) + nested match",
            plan: compile_plan(RULE_SUPPRESS_EMPTY)?,
            include_facts: false,
        },
        CompiledCase {
            name: "fact Route (no contains)",
            note: "lex(str) + repeating chain",
            plan: compile_plan(FACT_ROUTE_RAW)?,
            include_facts: true,
        },
        CompiledCase {
            name: "fact Route (+2 contains)",
            note: "lex(str) + chain + has_tags/has_auth",
            plan: compile_plan(FACT_ROUTE_WITH_CONTAINS)?,
            include_facts: true,
        },
        CompiledCase {
            name: "fact Route (+2 for each)",
            note: "lex(str) + Route + ROUTE_MISSING_*",
            plan: compile_plan(FACT_ROUTE_WITH_RULES)?,
            include_facts: true,
        },
    ];

    for case in &sub_cases {
        let label = if case.include_facts { "facts" } else { "diags" };
        let measured = measure(case.name, case.note, config.runs, || {
            let mut count = 0usize;

            for file in sources.iter() {
                if case.include_facts && label == "facts" {
                    let out = evaluate_source_with_facts(&case.plan, file, true)
                        .map_err(|errs| format!("Eval failed: {} error(s).", errs.len()))?;

                    count += out.facts.len() + out.diagnostics.len();
                } else {
                    let out = evaluate_source_with_facts(&case.plan, file, false)
                        .map_err(|errs| format!("Eval failed: {} error(s).", errs.len()))?;

                    count += out.diagnostics.len();
                }
            }

            Ok((count, 0))
        })?;
        cases.push(measured);
    }

    cases.push(measure(
        "extract_facts (full plan)",
        "Route facts only",
        config.runs,
        || {
            let mut count = 0usize;

            for file in sources.iter() {
                count += extract_facts(&full_plan, file)
                    .map_err(|errs| format!("Extract failed: {} error(s).", errs.len()))?
                    .len();
            }

            Ok((count, 0))
        },
    )?);

    println!(
        "rSpot app-code-suite Eval Breakdown (files: {}, {:.1} KiB, warmup: {WARMUP_RUNS}, runs: {})",
        config.files,
        total_bytes as f64 / 1024.0,
        config.runs
    );

    println!();
    println!("{}", render_table(&cases, baseline));

    Ok(())
}

fn ignore_rules(plan: &SourcePlan) -> IgnoreRules<'_> {
    IgnoreRules {
        comments: &plan.comments,
        comment_exceptions: &plan.comment_exceptions,
        strings: &plan.strings,
        interpolations: &plan.interpolations,
    }
}

fn compile_plan(rules_text: &str) -> Result<SourcePlan, String> {
    let ast = parse_definition_file(rules_text).map_err(|err| err.message)?;
    let source = ast
        .all_sources()
        .next()
        .ok_or_else(|| "Definition has no source block.".to_string())?;

    let mut interner = Interner::new();

    lower_source(source, &mut interner).map_err(|err| err.message)
}

fn measure(
    name: &'static str,
    note: &'static str,
    runs: usize,
    mut work: impl FnMut() -> Result<(usize, usize), String>,
) -> Result<BenchCase, String> {
    let mut sink = 0usize;

    for _ in 0..WARMUP_RUNS {
        let (a, b) = work()?;

        sink = sink.wrapping_add(a ^ b);
    }

    let mut samples = Vec::with_capacity(runs);

    for _ in 0..runs {
        let start = Instant::now();
        let (a, b) = work()?;

        samples.push(start.elapsed());
        sink = sink.wrapping_add(a ^ b);
    }

    std::hint::black_box(sink);

    Ok(BenchCase {
        name,
        note,
        median: median(&mut samples),
    })
}

fn median(samples: &mut [Duration]) -> Duration {
    samples.sort();
    let mid = samples.len() / 2;

    if samples.len() % 2 == 1 {
        samples[mid]
    } else {
        (samples[mid - 1] + samples[mid]) / 2
    }
}

fn render_table(cases: &[BenchCase], baseline: Duration) -> String {
    let mut table = Table::new().columns([
        Column::left("Phase / Case"),
        Column::right("Med ms"),
        Column::right("% of full"),
        Column::left("Notes"),
    ]);

    for case in cases {
        let pct = if baseline.is_zero() {
            0.0
        } else {
            (case.median.as_secs_f64() / baseline.as_secs_f64()) * 100.0
        };

        table.row([
            case.name.to_string(),
            format!("{:.2}", case.median.as_secs_f64() * 1000.0),
            format!("{pct:.1}%"),
            case.note.to_string(),
        ]);
    }

    table.render()
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Config, String> {
    let mut files = DEFAULT_FILES;
    let mut runs = DEFAULT_RUNS;
    let mut iter = args.into_iter();

    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--files" => {
                let raw = iter.next().ok_or("Missing value for '--files'.")?;

                files = raw
                    .parse::<usize>()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or_else(|| format!("Invalid '--files' value '{raw}'."))?;
            }
            "--runs" => {
                let raw = iter.next().ok_or("Missing value for '--runs'.")?;

                runs = raw
                    .parse::<usize>()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or_else(|| format!("Invalid '--runs' value '{raw}'."))?;
            }
            other => {
                return Err(format!("Unknown argument '{other}'. Usage: --files N --runs N"));
            }
        }
    }

    Ok(Config { files, runs })
}

fn build_csharp_sources(target_files: usize) -> (SourceTable, u64) {
    let mut table = SourceTable::new();
    let mut total_bytes = 0u64;
    let files_per_mod = 10;

    for idx in 0..target_files {
        let mod_idx = idx / files_per_mod;
        let file_idx = idx % files_per_mod;
        let content = build_csharp_file(mod_idx, file_idx);

        total_bytes += content.len() as u64;
        let path = format!("src/Mod{mod_idx:02}/Endpoints{file_idx:02}.cs");

        table.add(path, content);
    }

    (table, total_bytes)
}

fn build_csharp_file(mod_idx: usize, file_idx: usize) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "// Module Mod{mod_idx:02} endpoint file {file_idx}.");
    let _ = writeln!(out, "namespace App.Mod{mod_idx:02};\n");
    let _ = writeln!(out, "using System.Diagnostics.CodeAnalysis;\n");
    let _ = writeln!(out, "public static class Endpoints{file_idx:02}");
    let _ = writeln!(out, "{{");

    if mod_idx % 8 == 0 && file_idx == 2 {
        let _ = writeln!(out, "    [SuppressMessage(\"Performance\", \"CA1822\")]");
        let _ = writeln!(
            out,
            "    [SuppressMessage(\"Design\", \"CA1031\", Justification = \"   \")]"
        );
    } else {
        let _ = writeln!(
            out,
            "    [SuppressMessage(\"Style\", \"IDE0060\", Justification = \"Matches contract.\")]"
        );
    }

    let _ = writeln!(out, "    public static void Map(WebApplication app)");
    let _ = writeln!(out, "    {{");
    let _ = writeln!(out, "        // Console.WriteLine(\"ignored comment\");");
    let _ = writeln!(out, "        /* DateTime.Now inside block comment */");
    let _ = writeln!(out, "        var literal = \"DateTime.Now\";");
    let _ = writeln!(out, "        var verbatim = @\"Console.WriteLine(\\\"no\\\")\";");

    if mod_idx % 6 == 0 && file_idx == 1 {
        let _ = writeln!(out, "        Console.WriteLine(\"raw output\");");
    }

    if mod_idx % 7 == 0 && file_idx == 3 {
        let _ = writeln!(out, "        var stamp = $\"at-{{DateTime.Now}}\";");
    }

    for r in 0..4 {
        let verb = match r % 4 {
            0 => "MapGet",
            1 => "MapPost",
            2 => "MapPut",
            _ => "MapDelete",
        };

        let path = if mod_idx % 10 == 0 && file_idx == 4 && r == 0 {
            format!("/mod-{mod_idx:02}/f0/r0")
        } else {
            format!("/mod-{mod_idx:02}/f{file_idx}/r{r}")
        };

        let handler = format!("HandleMod{mod_idx:02}F{file_idx}R{r}");

        let _ = write!(out, "        app.{verb}(\"{path}\", {handler})");

        if !(mod_idx % 12 == 0 && file_idx == 5 && r == 1) {
            let _ = write!(out, "\n            .WithTags(\"Mod{mod_idx:02}\")");
        }

        if !(mod_idx % 12 == 0 && file_idx == 5 && r == 2) {
            let _ = write!(out, "\n            .RequireAuthorization()");
        }

        let _ = writeln!(out, ";\n");
    }

    let _ = writeln!(out, "    }}\n}}");

    out
}

const RULE_NO_RAW_OUTPUT: &str = r#"
source CSharp from "**/*.cs" excluding "**/obj/**", "**/bin/**", "**/Generated/**" {
  ignore comments "//", "/*".."*/"
  ignore strings "\"", "@\"".."\"" except "$\"".."{"
  pattern raw_output = ("Console" | "Debug") "." "WriteLine"
  warn NO_RAW_OUTPUT forbid kind:raw_output parens message "Avoid '{kind}'."
}
"#;

const RULE_NO_DATETIME_NOW: &str = r#"
source CSharp from "**/*.cs" excluding "**/obj/**", "**/bin/**", "**/Generated/**" {
  ignore comments "//", "/*".."*/"
  ignore strings "\"", "@\"".."\"" except "$\"".."{"
  warn NO_DATETIME_NOW forbid "DateTime" "." "Now" excluding "**/Tests/**" message "Use UtcNow."
}
"#;

const RULE_SUPPRESS_MISSING: &str = r#"
source CSharp from "**/*.cs" excluding "**/obj/**", "**/bin/**", "**/Generated/**" {
  ignore comments "//", "/*".."*/"
  ignore strings "\"", "@\"".."\"" except "$\"".."{"
  warn SUPPRESS_MISSING_REASON
    forbid "SuppressMessage" args:parens
    where args does not contain ("Justification" "=" str)
    message "Missing Justification."
}
"#;

const RULE_SUPPRESS_EMPTY: &str = r#"
source CSharp from "**/*.cs" excluding "**/obj/**", "**/bin/**", "**/Generated/**" {
  ignore comments "//", "/*".."*/"
  ignore strings "\"", "@\"".."\"" except "$\"".."{"
  info SUPPRESS_EMPTY_REASON
    forbid "SuppressMessage" parens match ("Justification" "=" reason:str)
    where reason.unquote().trim() == ""
    message "Empty justification ({reason})."
}
"#;

const FACT_ROUTE_RAW: &str = r#"
source CSharp from "**/*.cs" excluding "**/obj/**", "**/bin/**", "**/Generated/**" {
  ignore comments "//", "/*".."*/"
  ignore strings "\"", "@\"".."\"" except "$\"".."{"
  pattern route_verb = "MapGet" | "MapPost" | "MapPut" | "MapDelete"
  fact Route match verb:route_verb "(" path:str "," ident ("." ident)* ")" chain:("." ident "(" str? ")")*
}
"#;

const FACT_ROUTE_WITH_CONTAINS: &str = r#"
source CSharp from "**/*.cs" excluding "**/obj/**", "**/bin/**", "**/Generated/**" {
  ignore comments "//", "/*".."*/"
  ignore strings "\"", "@\"".."\"" except "$\"".."{"
  pattern route_verb = "MapGet" | "MapPost" | "MapPut" | "MapDelete"
  fact Route match verb:route_verb "(" path:str "," ident ("." ident)* ")" chain:("." ident "(" str? ")")* {
    has_tags = chain contains ".WithTags("
    has_auth = chain contains ".RequireAuthorization(" || chain contains ".AllowAnonymous("
  }
}
"#;

const FACT_ROUTE_WITH_RULES: &str = r#"
source CSharp from "**/*.cs" excluding "**/obj/**", "**/bin/**", "**/Generated/**" {
  ignore comments "//", "/*".."*/"
  ignore strings "\"", "@\"".."\"" except "$\"".."{"
  pattern route_verb = "MapGet" | "MapPost" | "MapPut" | "MapDelete"
  fact Route match verb:route_verb "(" path:str "," ident ("." ident)* ")" chain:("." ident "(" str? ")")* {
    has_tags = chain contains ".WithTags("
    has_auth = chain contains ".RequireAuthorization(" || chain contains ".AllowAnonymous("
  }
  warn ROUTE_MISSING_TAGS for each r in Route where !r.has_tags message "Missing tags."
  warn ROUTE_MISSING_AUTH for each r in Route where !r.has_auth message "Missing auth."
}
"#;

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{RULE_NO_RAW_OUTPUT, build_csharp_sources, compile_plan, median};

    #[test]
    fn median_odd_samples_returns_middle_duration() {
        // Arrange.
        let mut samples = [
            Duration::from_millis(30),
            Duration::from_millis(10),
            Duration::from_millis(20),
        ];

        // Act.
        let result = median(&mut samples);

        // Assert.
        assert_eq!(result, Duration::from_millis(20));
    }

    #[test]
    fn build_csharp_sources_creates_requested_count() {
        // Arrange.
        let expected = 12;

        // Act.
        let (table, bytes) = build_csharp_sources(expected);

        // Assert.
        assert_eq!((table.iter().count(), bytes > 0), (expected, true));
    }

    #[test]
    fn compile_plan_single_rule_returns_one_rule() {
        // Arrange.
        let rules = RULE_NO_RAW_OUTPUT;

        // Act.
        let plan = compile_plan(rules).unwrap();

        // Assert.
        assert_eq!(plan.rules.len(), 1);
    }
}
