// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Reproducible benchmark runner measuring `rspot analyze` end-to-end and by pipeline stage.
use std::collections::BTreeMap;
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use rspot_core::{
    CrossEvalPlan, DefineEnv, DerivedRule, Diagnostic, FactInstance, FileSetEnv, GroupRule, Interner, JoinRule,
    QueryRule, RequireAnyRule, SourcePlan, SourceTable, evaluate_cross_plan, evaluate_deferred_fact_rules,
    evaluate_groups, evaluate_joins, evaluate_queries, evaluate_require_any, evaluate_source_with_facts,
    evaluate_unique, lower_cross_fact_plan_located, lower_derived_rules_located_with_defines,
    lower_group_rules_with_defines, lower_join_rules_with_defines, lower_query_rules_with_defines,
    lower_require_any_rules, lower_source_with_defines, parse_definition_file,
};

use rspot_output::{Column, Table};

const DEFAULT_FILES_PER_SUITE: usize = 300;
const DEFAULT_RUNS: usize = 7;
const WARMUP_RUNS: usize = 1;

struct Config {
    files_per_suite: usize,
    runs: usize,
    bin_path: PathBuf,
}

enum SuiteRules {
    File(PathBuf),
    Generated(fn() -> &'static str),
}

struct SuiteSpec {
    name: &'static str,
    rules: SuiteRules,
    generator: fn(&Path, usize) -> std::io::Result<GeneratedRepo>,
}

struct GeneratedRepo {
    matched_files: usize,
    excluded_files: usize,
    total_bytes: u64,
    touch_file: PathBuf,
    touch_alt_a: String,
    touch_alt_b: String,
}

struct CompiledSuite {
    plans: Vec<SourcePlan>,
    derives: Vec<DerivedRule>,
    cross_plan: CrossEvalPlan,
    joins: Vec<JoinRule>,
    groups: Vec<GroupRule>,
    queries: Vec<QueryRule>,
    require_any: Vec<RequireAnyRule>,
    interner: Interner,
}

struct StageSample {
    def: Duration,
    io: Duration,
    eval: Duration,
    cross: Duration,
    total: Duration,
    diagnostics: usize,
}

struct BenchResult {
    name: &'static str,
    matched_files: usize,
    excluded_files: usize,
    total_bytes: u64,
    cli_min: Duration,
    cli_median: Duration,
    cli_max: Duration,
    warm_median: Duration,
    incr_median: Duration,
    def_median: Duration,
    io_median: Duration,
    eval_median: Duration,
    cross_median: Duration,
    inproc_median: Duration,
    diagnostics: usize,
}

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(name: &str) -> std::io::Result<Self> {
        let path = env::temp_dir().join(format!("rspot_bench_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);

        fs::create_dir_all(&path)?;

        Ok(Self { path })
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn main() -> Result<(), String> {
    let config = parse_args(env::args().skip(1))?;

    if !config.bin_path.is_file() {
        return Err(format!(
            "Binary '{}' not found. Run `cargo build --release --bin rspot` first or pass `--bin <path>`.",
            config.bin_path.display()
        ));
    }

    let examples_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("..")
        .join("examples");

    let suites = [
        SuiteSpec {
            name: "json-config-suite",
            rules: SuiteRules::File(examples_dir.join("json-config-suite").join("rules.rspot")),
            generator: generate_json_repo,
        },
        SuiteSpec {
            name: "policy-suite",
            rules: SuiteRules::File(examples_dir.join("policy-suite").join("rules.rspot")),
            generator: generate_policy_repo,
        },
        SuiteSpec {
            name: "app-code-suite",
            rules: SuiteRules::File(examples_dir.join("app-code-suite").join("rules.rspot")),
            generator: generate_csharp_repo,
        },
        SuiteSpec {
            name: "cross-fact-suite",
            rules: SuiteRules::Generated(cross_fact_rules),
            generator: generate_cross_fact_repo,
        },
    ];

    let root = TempDir::new("repos").map_err(|err| format!("Cannot create temp dir: {err}"))?;
    let mut results = Vec::with_capacity(suites.len());

    for suite in &suites {
        let suite_root = root.path.join(suite.name);
        let repo_dir = suite_root.join("repo");

        fs::create_dir_all(&repo_dir).map_err(|err| format!("Cannot create '{}': {err}", repo_dir.display()))?;
        let rules_path = match &suite.rules {
            SuiteRules::File(path) => path.clone(),
            SuiteRules::Generated(content) => {
                let path = suite_root.join("rules.rspot");

                fs::write(&path, content()).map_err(|err| format!("Cannot write '{}': {err}", path.display()))?;

                path
            }
        };

        let generated =
            (suite.generator)(&repo_dir, config.files_per_suite).map_err(|err| format!("Generate failed: {err}"))?;

        results.push(benchmark_suite(
            suite.name,
            &rules_path,
            &repo_dir,
            &generated,
            &config,
        )?);
    }

    println!(
        "rSpot Benchmark (warmup: {WARMUP_RUNS}, runs: {}, target files/suite: {}, bin: {})",
        config.runs,
        config.files_per_suite,
        config.bin_path.display()
    );

    println!();
    println!("End-to-end CLI (`rspot analyze --no-color --no-cache`):");
    println!("{}", render_cli_table(&results));
    println!();
    println!("CLI cache comparison (median ms):");
    println!("{}", render_cache_table(&results));
    println!();
    println!("In-process pipeline breakdown (median ms):");
    println!("{}", render_stage_table(&results));

    Ok(())
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Config, String> {
    let mut files_per_suite = DEFAULT_FILES_PER_SUITE;
    let mut runs = DEFAULT_RUNS;
    let mut bin_path = default_binary_path()?;
    let mut iter = args.into_iter();

    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--files" => {
                let raw = iter.next().ok_or("Missing value for '--files'.")?;

                files_per_suite = raw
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
            "--bin" => {
                let raw = iter.next().ok_or("Missing value for '--bin'.")?;

                bin_path = PathBuf::from(raw);
            }
            other => {
                return Err(format!(
                    "Unknown argument '{other}'. Usage: --files N --runs N --bin PATH"
                ));
            }
        }
    }

    Ok(Config {
        files_per_suite,
        runs,
        bin_path,
    })
}

fn default_binary_path() -> Result<PathBuf, String> {
    let exe = env::current_exe().map_err(|err| format!("Cannot resolve current exe: {err}"))?;
    let bin_name = format!("rspot{}", env::consts::EXE_SUFFIX);

    exe.parent()
        .and_then(Path::parent)
        .map(|dir| dir.join(bin_name))
        .ok_or_else(|| "Cannot determine target profile directory.".to_string())
}

fn benchmark_suite(
    name: &'static str,
    rules_path: &Path,
    repo_dir: &Path,
    generated: &GeneratedRepo,
    config: &Config,
) -> Result<BenchResult, String> {
    for _ in 0..WARMUP_RUNS {
        run_cli_once(&config.bin_path, rules_path, repo_dir, false)?;
        run_inproc_once(rules_path, repo_dir)?;
    }

    let mut cli_times = Vec::with_capacity(config.runs);
    let mut stage_samples = Vec::with_capacity(config.runs);

    for _ in 0..config.runs {
        cli_times.push(run_cli_once(&config.bin_path, rules_path, repo_dir, false)?);
        stage_samples.push(run_inproc_once(rules_path, repo_dir)?);
    }

    // Populate `.spot-cache/` before timing warm-cache and 1-file-modified runs.
    run_cli_once(&config.bin_path, rules_path, repo_dir, true)?;

    for _ in 0..WARMUP_RUNS {
        run_cli_once(&config.bin_path, rules_path, repo_dir, true)?;
    }

    let mut warm_times = Vec::with_capacity(config.runs);

    for _ in 0..config.runs {
        warm_times.push(run_cli_once(&config.bin_path, rules_path, repo_dir, true)?);
    }

    let mut incr_times = Vec::with_capacity(config.runs);

    for run in 0..config.runs {
        let next = if run % 2 == 0 {
            &generated.touch_alt_b
        } else {
            &generated.touch_alt_a
        };

        fs::write(&generated.touch_file, next)
            .map_err(|err| format!("Cannot update '{}': {err}", generated.touch_file.display()))?;

        incr_times.push(run_cli_once(&config.bin_path, rules_path, repo_dir, true)?);
    }

    fs::write(&generated.touch_file, &generated.touch_alt_a)
        .map_err(|err| format!("Cannot restore '{}': {err}", generated.touch_file.display()))?;

    cli_times.sort();
    let cli_min = cli_times[0];
    let cli_max = cli_times[cli_times.len() - 1];
    let cli_median = median(&mut cli_times);
    let warm_median = median(&mut warm_times);
    let incr_median = median(&mut incr_times);

    let mut defs: Vec<Duration> = stage_samples.iter().map(|s| s.def).collect();
    let mut ios: Vec<Duration> = stage_samples.iter().map(|s| s.io).collect();
    let mut evals: Vec<Duration> = stage_samples.iter().map(|s| s.eval).collect();
    let mut crosses: Vec<Duration> = stage_samples.iter().map(|s| s.cross).collect();
    let mut totals: Vec<Duration> = stage_samples.iter().map(|s| s.total).collect();
    let diagnostics = stage_samples[0].diagnostics;

    Ok(BenchResult {
        name,
        matched_files: generated.matched_files,
        excluded_files: generated.excluded_files,
        total_bytes: generated.total_bytes,
        cli_min,
        cli_median,
        cli_max,
        warm_median,
        incr_median,
        def_median: median(&mut defs),
        io_median: median(&mut ios),
        eval_median: median(&mut evals),
        cross_median: median(&mut crosses),
        inproc_median: median(&mut totals),
        diagnostics,
    })
}

fn run_cli_once(bin_path: &Path, rules_path: &Path, repo_dir: &Path, use_cache: bool) -> Result<Duration, String> {
    let mut cmd = Command::new(bin_path);

    cmd.args(["analyze", "--no-color"]);

    if !use_cache {
        cmd.arg("--no-cache");
    }

    let start = Instant::now();
    let output = cmd
        .arg(rules_path)
        .arg(repo_dir)
        .output()
        .map_err(|err| format!("Failed to run '{}': {err}", bin_path.display()))?;

    let elapsed = start.elapsed();

    let code = output.status.code();
    let stdout = String::from_utf8_lossy(&output.stdout);

    if !matches!(code, Some(0) | Some(1)) || !stdout.contains("Analyzed ") || !output.stderr.is_empty() {
        let stderr = String::from_utf8_lossy(&output.stderr);

        return Err(format!(
            "Unexpected CLI result (exit {code:?}) for '{}'. stderr: {stderr}",
            rules_path.display()
        ));
    }

    Ok(elapsed)
}

fn run_inproc_once(rules_path: &Path, repo_dir: &Path) -> Result<StageSample, String> {
    let total_start = Instant::now();

    let def_start = Instant::now();
    let suite = compile_definition(rules_path)?;
    let def = def_start.elapsed();

    let io_start = Instant::now();
    let sources = load_sources(&suite, repo_dir)?;
    let io = io_start.elapsed();

    let mut diagnostics = Vec::new();
    let has_cross_computed = suite.plans.iter().any(SourcePlan::has_cross_computed);
    let has_deferred_rules = suite
        .plans
        .iter()
        .any(|plan| plan.fact_rules.iter().any(|rule| rule.deferred));

    let has_cross_plan = !suite.cross_plan.is_empty();
    let has_joins = !suite.joins.is_empty();
    let has_groups = !suite.groups.is_empty();
    let has_queries = !suite.queries.is_empty();
    let has_require_any = !suite.require_any.is_empty();
    let has_cross_source = has_cross_computed
        || has_deferred_rules
        || has_cross_plan
        || has_joins
        || has_groups
        || has_queries
        || has_require_any;
    let mut facts_by_source: BTreeMap<String, Vec<FactInstance>> = BTreeMap::new();
    let mut eval = Duration::ZERO;
    let mut cross = Duration::ZERO;

    for plan in &suite.plans {
        let eval_start = Instant::now();
        let need_facts = has_cross_source || !plan.unique_rules.is_empty();
        let mut plan_facts = Vec::new();

        for file in sources.iter() {
            if !plan.matches_path(file.path()) {
                continue;
            }

            let out = evaluate_source_with_facts(plan, file, need_facts)
                .map_err(|errs| format!("Eval failed with {} error(s).", errs.len()))?;

            diagnostics.extend(out.diagnostics);
            plan_facts.extend(out.facts);
        }

        eval += eval_start.elapsed();

        let cross_start = Instant::now();

        if !has_cross_computed && !plan.unique_rules.is_empty() {
            let found = evaluate_unique(plan, &plan_facts)
                .map_err(|errs| format!("Unique eval failed with {} error(s).", errs.len()))?;

            diagnostics.extend(found);
        }

        if has_cross_source {
            let name = suite.interner.resolve(plan.name).to_string();

            facts_by_source.insert(name, plan_facts);
        }

        cross += cross_start.elapsed();
    }

    if has_cross_source {
        let cross_start = Instant::now();

        if has_cross_plan {
            evaluate_cross_plan(&suite.cross_plan, &suite.plans, &suite.derives, &mut facts_by_source)
                .map_err(|errs| format!("Cross eval failed with {} error(s).", errs.len()))?;
        }

        if has_cross_computed {
            for plan in &suite.plans {
                if !plan.unique_rules.is_empty() {
                    let name = suite.interner.resolve(plan.name);

                    if let Some(plan_facts) = facts_by_source.get(name) {
                        let found = evaluate_unique(plan, plan_facts)
                            .map_err(|errs| format!("Unique eval failed with {} error(s).", errs.len()))?;

                        diagnostics.extend(found);
                    }
                }
            }
        }

        if has_deferred_rules {
            let found = evaluate_deferred_fact_rules(&suite.plans, &suite.interner, &facts_by_source)
                .map_err(|errs| format!("Fact rule eval failed with {} error(s).", errs.len()))?;

            diagnostics.extend(found);
        }

        if has_joins {
            let found = evaluate_joins(&suite.joins, &facts_by_source)
                .map_err(|errs| format!("Join eval failed with {} error(s).", errs.len()))?;

            diagnostics.extend(found);
        }

        if has_groups {
            let found = evaluate_groups(&suite.groups, &facts_by_source)
                .map_err(|errs| format!("Group eval failed with {} error(s).", errs.len()))?;

            diagnostics.extend(found);
        }

        if has_queries {
            let found = evaluate_queries(&suite.queries, &facts_by_source)
                .map_err(|errs| format!("Query eval failed with {} error(s).", errs.len()))?;

            diagnostics.extend(found);
        }

        if has_require_any {
            let found = evaluate_require_any(&suite.require_any, &facts_by_source);

            diagnostics.extend(found);
        }

        cross += cross_start.elapsed();
    }

    sort_diagnostics(&mut diagnostics, &sources, &suite.interner);
    let total = total_start.elapsed();

    Ok(StageSample {
        def,
        io,
        eval,
        cross,
        total,
        diagnostics: diagnostics.len(),
    })
}

fn compile_definition(path: &Path) -> Result<CompiledSuite, String> {
    let text = fs::read_to_string(path).map_err(|err| format!("Cannot read '{}': {err}", path.display()))?;
    let ast = parse_definition_file(&text).map_err(|err| err.message)?;
    let defines = DefineEnv::compile(&ast.defines).map_err(|err| err.error.message)?;
    let file_sets = FileSetEnv::compile(&ast.file_sets).map_err(|err| err.error.message)?;
    let mut interner = Interner::new();
    let mut plans = Vec::new();

    for source_ast in ast.all_sources() {
        let resolved = file_sets.resolve_source(source_ast).map_err(|err| err.message)?;

        plans.push(lower_source_with_defines(&resolved, &defines, &mut interner).map_err(|err| err.message)?);
    }

    let (derives, _) = lower_derived_rules_located_with_defines(&ast.derive_rules, &plans, &defines, &interner)
        .map_err(|err| err.error.message)?;

    let cross_plan = lower_cross_fact_plan_located(&plans, &derives, &interner).map_err(|err| err.error.message)?;
    let joins = lower_join_rules_with_defines(&ast.join_rules, &plans, &derives, &defines, &mut interner)
        .map_err(|err| err.message)?;

    let groups = lower_group_rules_with_defines(&ast.group_rules, &plans, &derives, &defines, &mut interner)
        .map_err(|err| err.message)?;

    let queries = lower_query_rules_with_defines(&ast.query_rules, &plans, &derives, &defines, &mut interner)
        .map_err(|err| err.message)?;

    let require_any =
        lower_require_any_rules(&ast.require_any_rules, &plans, &derives, &mut interner).map_err(|err| err.message)?;

    Ok(CompiledSuite {
        plans,
        derives,
        cross_plan,
        joins,
        groups,
        queries,
        require_any,
        interner,
    })
}

fn load_sources(suite: &CompiledSuite, root: &Path) -> Result<SourceTable, String> {
    let mut paths = Vec::new();

    walk_dir(root, root, suite, &mut paths).map_err(|err| format!("Cannot walk '{}': {err}", root.display()))?;
    paths.sort();

    let mut table = SourceTable::new();

    for path in paths {
        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");

        let content = fs::read_to_string(&path).map_err(|err| format!("Cannot read '{}': {err}", path.display()))?;

        table.add(relative, content);
    }

    Ok(table)
}

fn walk_dir(root: &Path, current: &Path, suite: &CompiledSuite, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in fs::read_dir(current)? {
        let entry = entry?;
        let file_type = entry.file_type()?;

        if file_type.is_symlink() {
            continue;
        }

        let path = entry.path();

        if file_type.is_dir() {
            walk_dir(root, &path, suite, out)?;

            continue;
        }

        if file_type.is_file() {
            let relative = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");

            if suite.plans.iter().any(|plan| plan.matches_path(&relative)) {
                out.push(path);
            }
        }
    }

    Ok(())
}

fn sort_diagnostics(diagnostics: &mut [Diagnostic], sources: &SourceTable, interner: &Interner) {
    diagnostics.sort_by(|a, b| {
        let key_a = a.location.map(|loc| (sources.get(loc.source).path(), loc.span.start));
        let key_b = b.location.map(|loc| (sources.get(loc.source).path(), loc.span.start));

        key_a
            .cmp(&key_b)
            .then_with(|| interner.resolve(a.rule_id).cmp(interner.resolve(b.rule_id)))
    });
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

fn render_cli_table(results: &[BenchResult]) -> String {
    let mut table = Table::new().columns([
        Column::left("Suite"),
        Column::right("Files"),
        Column::right("Excl"),
        Column::right("KiB"),
        Column::right("Findings"),
        Column::right("Min ms"),
        Column::right("Med ms"),
        Column::right("Max ms"),
        Column::right("Files/s"),
        Column::right("MiB/s"),
    ]);

    for r in results {
        let secs = r.cli_median.as_secs_f64();
        let files_per_sec = r.matched_files as f64 / secs;
        let mib_per_sec = (r.total_bytes as f64 / (1024.0 * 1024.0)) / secs;

        table.row([
            r.name.to_string(),
            r.matched_files.to_string(),
            r.excluded_files.to_string(),
            format!("{:.1}", r.total_bytes as f64 / 1024.0),
            r.diagnostics.to_string(),
            format_ms(r.cli_min),
            format_ms(r.cli_median),
            format_ms(r.cli_max),
            format!("{files_per_sec:.0}"),
            format!("{mib_per_sec:.1}"),
        ]);
    }

    table.render()
}

fn render_cache_table(results: &[BenchResult]) -> String {
    let mut table = Table::new().columns([
        Column::left("Suite"),
        Column::right("Cold ms"),
        Column::right("Warm ms"),
        Column::right("Warm x"),
        Column::right("1-file ms"),
        Column::right("1-file x"),
    ]);

    for r in results {
        let warm_speedup = speedup(r.cli_median, r.warm_median);
        let incr_speedup = speedup(r.cli_median, r.incr_median);

        table.row([
            r.name.to_string(),
            format_ms(r.cli_median),
            format_ms(r.warm_median),
            format!("{warm_speedup:.2}x"),
            format_ms(r.incr_median),
            format!("{incr_speedup:.2}x"),
        ]);
    }

    table.render()
}

fn speedup(baseline: Duration, candidate: Duration) -> f64 {
    if candidate.is_zero() {
        0.0
    } else {
        baseline.as_secs_f64() / candidate.as_secs_f64()
    }
}

fn render_stage_table(results: &[BenchResult]) -> String {
    let mut table = Table::new().columns([
        Column::left("Suite"),
        Column::right("Def"),
        Column::right("IO"),
        Column::right("Eval"),
        Column::right("Cross"),
        Column::right("Total"),
        Column::right("Eval %"),
    ]);

    for r in results {
        let eval_pct = if r.inproc_median.is_zero() {
            0.0
        } else {
            (r.eval_median.as_secs_f64() / r.inproc_median.as_secs_f64()) * 100.0
        };

        table.row([
            r.name.to_string(),
            format_ms(r.def_median),
            format_ms(r.io_median),
            format_ms(r.eval_median),
            format_ms(r.cross_median),
            format_ms(r.inproc_median),
            format!("{eval_pct:.1}%"),
        ]);
    }

    table.render()
}

fn format_ms(duration: Duration) -> String {
    format!("{:.2}", duration.as_secs_f64() * 1000.0)
}

fn write_counted(path: &Path, content: &str, bytes: &mut u64) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    fs::write(path, content)?;
    *bytes += content.len() as u64;

    Ok(())
}

fn generate_json_repo(root: &Path, target_files: usize) -> std::io::Result<GeneratedRepo> {
    let mut matched = 0;
    let mut total_bytes = 0;
    let mut service_idx = 0;

    let mut touch_file = PathBuf::new();
    let mut touch_alt_a = String::new();
    let mut touch_alt_b = String::new();

    while matched < target_files {
        let dir = root.join("services").join(format!("service_{service_idx:03}"));
        let allow_plain = service_idx % 15 == 0;
        let base_json = build_appsettings_json(service_idx, allow_plain);
        let base_path = dir.join("appsettings.json");

        write_counted(&base_path, &base_json, &mut total_bytes)?;

        if matched == 0 {
            touch_file = base_path;
            touch_alt_b = format!("{base_json}\n");
            touch_alt_a = base_json;
        }

        matched += 1;

        if matched < target_files && service_idx % 10 != 0 {
            let dev_json = build_dev_appsettings_json(service_idx);

            write_counted(&dir.join("appsettings.Development.json"), &dev_json, &mut total_bytes)?;
            matched += 1;
        }

        service_idx += 1;
    }

    Ok(GeneratedRepo {
        matched_files: matched,
        excluded_files: 0,
        total_bytes,
        touch_file,
        touch_alt_a,
        touch_alt_b,
    })
}

fn build_appsettings_json(index: usize, allow_plain_text: bool) -> String {
    let sec_entry = if allow_plain_text {
        "    \"AllowPlainText\": true,"
    } else {
        "    \"RequireHttps\": true,"
    };

    format!(
        "{{\n  \"Service\": {{\n    \"Name\": \"service-{index:03}\",\n    \"Region\": \"eu-west-1\",\n    \
         \"Tier\": \"standard\"\n  }},\n  \"Logging\": {{\n    \"LogLevel\": {{\n      \
         \"Default\": \"Information\",\n      \"Microsoft.AspNetCore\": \"Warning\",\n      \
         \"System.Net.Http\": \"Warning\"\n    }}\n  }},\n  \
         \"ConnectionStrings\": {{\n    \"Primary\": \"Host=db-{index:03}.internal;Database=svc_{index:03}\",\n    \
         \"Cache\": \"redis-{index:03}.internal:6379\"\n  }},\n  \"FeatureFlags\": {{\n    \"EnableMetrics\": true,\n  \
         \"EnableTracing\": true,\n    \"AllowPlainText\": false\n  }},\n  \"Security\": {{\n{sec_entry}\n    \
         \"MinTlsVersion\": \"1.3\",\n    \
         \"Note\": \"Never set \\\"AllowPlainText\\\": true in production.\"\n  }},\n  \
         \"Telemetry\": {{\n    \"SamplingRate\": 0.1,\n    \"Exporter\": \"otlp\"\n  }}\n}}\n"
    )
}

fn build_dev_appsettings_json(index: usize) -> String {
    format!(
        "{{\n  \"Service\": {{\n    \"Name\": \"service-{index:03}\",\n    \"Environment\": \"Development\"\n  }},\n  \
         \"Logging\": {{\n    \"LogLevel\": {{\n      \"Default\": \"Debug\",\n      \"Microsoft\": \"Information\"\n  \
         }}\n  }},\n  \"ConnectionStrings\": {{\n    \"Primary\": \"Host=localhost;Database=svc_{index:03}_dev\"\n  \
         }},\n  \"Telemetry\": {{\n    \"SamplingRate\": 1.0,\n    \"Exporter\": \"console\"\n  }}\n}}\n"
    )
}

fn generate_policy_repo(root: &Path, target_files: usize) -> std::io::Result<GeneratedRepo> {
    let mut matched = 0;
    let mut total_bytes = 0;
    let files_per_pkg = 6;

    let mut touch_file = PathBuf::new();
    let mut touch_alt_a = String::new();
    let mut touch_alt_b = String::new();

    while matched < target_files {
        let pkg_idx = matched / files_per_pkg;
        let file_idx = matched % files_per_pkg;
        let bad_name = pkg_idx % 12 == 0 && file_idx == 5;
        let filename = if bad_name {
            format!("Credits_{file_idx}.policy")
        } else {
            format!("rules_{file_idx}_policy.policy")
        };

        let content = build_policy_file(pkg_idx, file_idx);
        let path = root.join("policies").join(format!("pkg_{pkg_idx:03}")).join(filename);

        write_counted(&path, &content, &mut total_bytes)?;

        if matched == 0 {
            touch_file = path;
            touch_alt_b = format!("{content}// bench dirty\n");
            touch_alt_a = content;
        }

        matched += 1;
    }

    Ok(GeneratedRepo {
        matched_files: matched,
        excluded_files: 0,
        total_bytes,
        touch_file,
        touch_alt_a,
        touch_alt_b,
    })
}

fn build_policy_file(pkg_idx: usize, file_idx: usize) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "// Policy definitions for package pkg_{pkg_idx:03}, file {file_idx}."
    );

    let _ = writeln!(out, "package pkg_{pkg_idx:03}\n");
    let _ = writeln!(out, "import \"core/roles\" as roles");
    let _ = writeln!(out, "import \"core/claims\" as claims");

    let unused_import = pkg_idx % 10 == 0 && file_idx == 0;

    if unused_import {
        let _ = writeln!(out, "import \"core/audit\" as audit");
        let _ = writeln!(out, "// audit.Record is commented out.");
    }

    let _ = writeln!(out);
    let duplicate = pkg_idx % 15 == 0 && file_idx == 1;

    for rule_idx in 0..4 {
        let rule_name = if duplicate && rule_idx == 0 {
            "allow_f0_r0".to_string()
        } else {
            format!("allow_f{file_idx}_r{rule_idx}")
        };

        let _ = writeln!(out, "rule {rule_name} {{");
        let _ = writeln!(out, "  description \"Checks principal access for slot {rule_idx}.\"");
        let _ = writeln!(out, "  permit roles.Reader");
        let _ = writeln!(out, "  require claims.Tenant");
        let _ = writeln!(out, "}}\n");
    }

    out
}

fn generate_csharp_repo(root: &Path, target_files: usize) -> std::io::Result<GeneratedRepo> {
    let mut matched = 0;
    let mut total_bytes = 0;
    let files_per_mod = 10;

    let mut touch_file = PathBuf::new();
    let mut touch_alt_a = String::new();
    let mut touch_alt_b = String::new();

    while matched < target_files {
        let mod_idx = matched / files_per_mod;
        let file_idx = matched % files_per_mod;
        let content = build_csharp_file(mod_idx, file_idx);
        let path = root
            .join("src")
            .join(format!("Mod{mod_idx:02}"))
            .join(format!("Endpoints{file_idx:02}.cs"));

        write_counted(&path, &content, &mut total_bytes)?;

        if matched == 0 {
            touch_file = path;
            touch_alt_b = format!("{content}// bench dirty\n");
            touch_alt_a = content;
        }

        matched += 1;
    }

    let excluded_count = (target_files / 20).max(2);
    let mut excluded_bytes = 0;

    for idx in 0..excluded_count {
        let dir = if idx % 2 == 0 { "Tests" } else { "Generated" };
        let path = root.join("src").join(dir).join(format!("Skipped{idx:02}.cs"));
        let content =
            format!("// Excluded fixture file {idx}.\nConsole.WriteLine(\"ignored\");\nvar now = DateTime.Now;\n");

        write_counted(&path, &content, &mut excluded_bytes)?;
    }

    Ok(GeneratedRepo {
        matched_files: matched,
        excluded_files: excluded_count,
        total_bytes,
        touch_file,
        touch_alt_a,
        touch_alt_b,
    })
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

    let routes = 4;

    for r in 0..routes {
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

fn cross_fact_rules() -> &'static str {
    r#"files ServiceFiles = "**/*.svc"
define norm(text) = text.lower().trim()

source License from "**/LICENSE" {
  fact File per file
}

source Services from ServiceFiles {
  ignore comments "//"

  fact Endpoint match "endpoint" name:ident handler:ident weight:int route:str {
    norm_name = norm(name)
    resolved_route = resolve(route.unquote(), matching Tokens.Token on (key), value)
    has_doc = exists matching Docs.Doc on (name)
    doc_count = count(matching Docs.Doc on (name))
    owner = lookup(matching Handlers.Handler on (handler == name), owner).lower()
  }

  fact Webhook match "webhook" name:ident handler:ident weight:int route:str {
    norm_name = norm(name)
    resolved_route = resolve(route.unquote(), matching Tokens.Token on (key), value)
    has_doc = exists matching Docs.Doc on (name)
    doc_count = count(matching Docs.Doc on (name))
    owner = lookup(matching Handlers.Handler on (handler == name), owner).lower()
  }
}

source Handlers from ServiceFiles {
  ignore comments "//"
  fact Handler match "handler" name:ident owner:ident service:ident
}

source Tokens from "**/*.tok" {
  ignore comments "//"
  fact Token match "token" key:ident value:str
}

source Docs from "**/*.doc" {
  ignore comments "//"
  fact Doc match "doc" name:ident
}

source Graph from "**/*.dep" {
  ignore comments "//"
  fact Edge match "edge" from:ident "->" to:ident
}

derive Flow.EndpointHandler from Services.Endpoint
  join Handlers.Handler as h on (handler == name) {
    service = h.service
  }

derive Flow.EndpointService from Flow.EndpointHandler
  left join Handlers.Handler as target on (service == name)

derive All.Entry from Services.Endpoint
  union Services.Webhook

derive Dep.Cycles from Graph.Edge
  transitive on (to == from) as end
  max depth 6
  where from == end.to

error MISSING_LICENSE
  require any License.File
  message "Repository is missing a LICENSE file."

warn ENDPOINT_UNDOCUMENTED
  for each e in All.Entry
  where !e.has_doc
  message "Entry '{e.norm_name}' ({e.resolved_route}) has no doc."

warn HANDLER_MISSING_TARGET
  for each r in Flow.EndpointService
  where !r.target.matched
  message "Endpoint '{r.name}' points to unmatched service '{r.service}'."

warn HEAVY_MODULE
  group Services.Endpoint by (file.dir)
  where sum(weight) > 20
  message "Module '{file.dir}' exceeds endpoint weight budget ({sum(weight)})."

error CIRCULAR_DEP
  for each c in Dep.Cycles
  message "Cycle on '{c.from}' ({c.depth} hop(s))."
"#
}

fn generate_cross_fact_repo(root: &Path, target_files: usize) -> std::io::Result<GeneratedRepo> {
    let mut matched = 0;
    let mut total_bytes = 0;
    let mut touch_file = PathBuf::new();
    let mut touch_alt_a = String::new();
    let mut touch_alt_b = String::new();

    write_counted(&root.join("LICENSE"), "Benchmark license.\n", &mut total_bytes)?;
    matched += 1;

    let cluster_size = 8;
    let mut svc_idx = 0;

    while matched < target_files {
        let cluster = svc_idx / cluster_size;
        let slot = svc_idx % cluster_size;
        let dir = root.join("clusters").join(format!("c{cluster:03}"));

        let svc_content = build_cross_service_file(cluster, slot);
        let svc_path = dir.join(format!("svc_{slot:02}.svc"));
        write_counted(&svc_path, &svc_content, &mut total_bytes)?;
        if touch_file.as_os_str().is_empty() {
            touch_file = svc_path;
            touch_alt_b = format!("{svc_content}// bench dirty\n");
            touch_alt_a = svc_content;
        }
        matched += 1;

        if matched < target_files {
            let tok_content = format!("// Tokens for c{cluster:03}.\ntoken base_{cluster}_{slot} \"/v1/c{cluster}\"\n");

            write_counted(&dir.join(format!("tok_{slot:02}.tok")), &tok_content, &mut total_bytes)?;
            matched += 1;
        }

        if matched < target_files {
            let doc_content = if slot % 4 == 0 {
                format!("// No doc for entry_{cluster}_{slot}.\n")
            } else {
                format!("// Docs.\ndoc entry_{cluster}_{slot}\n")
            };

            write_counted(&dir.join(format!("doc_{slot:02}.doc")), &doc_content, &mut total_bytes)?;
            matched += 1;
        }

        if matched < target_files {
            let next_slot = if slot == cluster_size - 1 { 0 } else { slot + 1 };
            let dep_content = if slot == cluster_size - 1 && cluster % 6 != 0 {
                format!("// Leaf node.\nedge n_{cluster}_{slot} -> leaf_{cluster}\n")
            } else {
                format!("// Cluster edge.\nedge n_{cluster}_{slot} -> n_{cluster}_{next_slot}\n")
            };

            write_counted(&dir.join(format!("dep_{slot:02}.dep")), &dep_content, &mut total_bytes)?;
            matched += 1;
        }

        svc_idx += 1;
    }

    Ok(GeneratedRepo {
        matched_files: matched,
        excluded_files: 0,
        total_bytes,
        touch_file,
        touch_alt_a,
        touch_alt_b,
    })
}

fn build_cross_service_file(cluster: usize, slot: usize) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "// Service cluster {cluster}, slot {slot}.");
    let _ = writeln!(
        out,
        "handler h_{cluster}_{slot} Team{} h_{cluster}_{}",
        slot % 3,
        (slot + 1) % 8
    );

    let weight = if slot == 0 { 10 } else { 4 };
    let _ = writeln!(
        out,
        "endpoint entry_{cluster}_{slot} h_{cluster}_{slot} {weight} \"{{base_{cluster}_{slot}}}/items/{slot}\""
    );

    let _ = writeln!(
        out,
        "webhook hook_{cluster}_{slot} h_{cluster}_{slot} 2 \"{{base_{cluster}_{slot}}}/hooks/{slot}\""
    );

    out
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{
        TempDir, generate_cross_fact_repo, generate_csharp_repo, generate_json_repo, generate_policy_repo, median,
        speedup,
    };

    #[test]
    fn median_odd_sample_count_returns_middle_value() {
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
    fn median_even_sample_count_averages_middle_pair() {
        // Arrange.
        let mut samples = [
            Duration::from_millis(40),
            Duration::from_millis(10),
            Duration::from_millis(30),
            Duration::from_millis(20),
        ];

        // Act.
        let result = median(&mut samples);

        // Assert.
        assert_eq!(result, Duration::from_millis(25));
    }

    #[test]
    fn generate_json_repo_creates_requested_file_count() {
        // Arrange.
        let dir = TempDir::new("unit_json").unwrap();

        // Act.
        let repo = generate_json_repo(&dir.path, 25).unwrap();

        // Assert.
        assert_eq!(repo.matched_files, 25);
    }

    #[test]
    fn generate_policy_repo_creates_requested_file_count() {
        // Arrange.
        let dir = TempDir::new("unit_policy").unwrap();

        // Act.
        let repo = generate_policy_repo(&dir.path, 18).unwrap();

        // Assert.
        assert_eq!(repo.matched_files, 18);
    }

    #[test]
    fn generate_csharp_repo_creates_matched_and_excluded_files() {
        // Arrange.
        let dir = TempDir::new("unit_csharp").unwrap();

        // Act.
        let repo = generate_csharp_repo(&dir.path, 20).unwrap();

        // Assert.
        assert_eq!((repo.matched_files, repo.excluded_files), (20, 2));
    }

    #[test]
    fn generate_cross_fact_repo_creates_requested_file_count() {
        // Arrange.
        let dir = TempDir::new("unit_cross_fact").unwrap();

        // Act.
        let repo = generate_cross_fact_repo(&dir.path, 21).unwrap();

        // Assert.
        assert_eq!(repo.matched_files, 21);
    }

    #[test]
    fn speedup_positive_durations_returns_ratio() {
        // Arrange.
        let baseline = Duration::from_millis(40);
        let candidate = Duration::from_millis(10);

        // Act.
        let ratio = speedup(baseline, candidate);

        // Assert.
        assert_eq!(ratio, 4.0);
    }
}
