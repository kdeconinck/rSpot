// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Handler for the `rspot analyze <def> <dir>` subcommand.
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use rspot_ansi::{Color, Style};
use rspot_cmd::{ArgSpec, Command, CommandIo, CommandSpec, FlagSpec, ParsedArgs};
use rspot_core::{
    CompiledGlob, Diagnostic, EvalError, FactInstance, Interner, Severity, SourceEval, SourceFile, SourceId,
    SourcePlan, SourceTable, SuppressedDiagnostic, collect_expr_fact_refs, evaluate_cross_plan_with_liveness,
    evaluate_deferred_fact_rules, evaluate_groups, evaluate_joins, evaluate_queries, evaluate_require_any,
    evaluate_source_with_facts, evaluate_unique, filter_suppressed_diagnostics_detailed,
};
use rspot_output::Table;

use crate::baseline::Baseline;
use crate::cache::{AnalysisCache, CacheOptions, FileMeta};
use crate::definition::{CompiledSuite, load_definition};
use crate::files::collect_files_matching_entries;
use crate::filter::{RuleFilter, collect_rule_tags};
use crate::machine_output::{OutputFormat, ReportOptions, format_github, format_html, format_json, format_sarif};
use crate::playground_bundle::build_playground_bundles;
use crate::snippet::format_snippet;

/// Runs a `.rspot` definition against every matching file in a directory.
pub struct AnalyzeCommand;

impl Command for AnalyzeCommand {
    fn spec(&self) -> CommandSpec {
        CommandSpec::new("analyze", "Analyze files matching a definition in a directory.")
            .arg(ArgSpec::required("def", "Path to the .rspot definition file."))
            .arg(ArgSpec::required("dir", "Target directory to analyze."))
            .flag(FlagSpec::option(
                "format",
                "Output format: text (default), json, sarif, html, or github.",
            ))
            .flag(FlagSpec::option("group-by", "Group text findings by 'file' (default) or 'diagnostic'.").short('g'))
            .flag(FlagSpec::flag(
                "show-snippets",
                "Include source snippets in text, SARIF, or HTML reports.",
            ))
            .flag(FlagSpec::flag(
                "show-suppressed",
                "List diagnostics suppressed by inline spot:ignore directives in text output.",
            ))
            .flag(FlagSpec::option(
                "select",
                "Comma-separated rule IDs or tags to include (prefix with 'tag:' for tags only).",
            ))
            .flag(FlagSpec::option(
                "ignore",
                "Comma-separated rule IDs or tags to exclude (overrides '--select').",
            ))
            .flag(FlagSpec::option(
                "severity",
                "Minimum diagnostic severity to report: 'info', 'warn', or 'error'.",
            ))
            .flag(FlagSpec::option(
                "baseline",
                "Ignore findings recorded in a baseline JSON file.",
            ))
            .flag(FlagSpec::option(
                "write-baseline",
                "Write current findings to a baseline JSON file and exit 0.",
            ))
            .flag(FlagSpec::flag("no-cache", "Bypass analysis cache reads and writes."))
            .flag(FlagSpec::flag("no-color", "Disable ANSI color output.").short('n'))
    }

    fn run(&self, args: &ParsedArgs, io: &mut CommandIo<'_>) -> ExitCode {
        let opts = match AnalyzeOptions::parse(args, io) {
            Ok(opts) => opts,
            Err(message) => {
                io.write_error(&message);
                return ExitCode::FAILURE;
            }
        };
        io.color = opts.color;

        let def_path = Path::new(&args.positionals()[0]);
        let target_dir = Path::new(&args.positionals()[1]);
        let started = Instant::now();
        let loaded = match load_definition(def_path) {
            Ok(loaded) => loaded,
            Err(message) => {
                io.write_error(&message);
                return ExitCode::FAILURE;
            }
        };

        let cache = opts.use_cache.then(|| AnalysisCache::new(target_dir, &loaded.text));
        let suite = &loaded.suite;
        let (files, mut diagnostics, suppressed_entries) =
            match run_analysis(suite, target_dir, cache.as_ref(), &opts.rule_filter, io) {
                Some(outcome) => outcome,
                None => return ExitCode::FAILURE,
            };

        if let Some(path) = opts.write_baseline_path {
            return save_baseline(path, opts.format, &diagnostics, &files, &suite.interner, io);
        }

        let notes = SummaryNotes {
            suppressed: suppressed_entries.len(),
            baselined: opts
                .baseline
                .as_ref()
                .map_or(0, |b| b.filter_diagnostics(&mut diagnostics, &files, &suite.interner)),
        };
        let counts = count_severities(&diagnostics);
        let report = AnalysisReport {
            loaded: &loaded,
            diagnostics: &diagnostics,
            suppressed_entries: &suppressed_entries,
            files: &files,
            target_dir,
            counts: &counts,
            notes,
            elapsed: started.elapsed(),
            opts: &opts,
        };
        emit_analysis_report(&report, io);

        if counts.errors > 0 {
            ExitCode::FAILURE
        } else {
            ExitCode::SUCCESS
        }
    }
}

struct AnalyzeOptions<'a> {
    format: OutputFormat,
    color: bool,
    group_by: GroupBy,
    show_snippets: bool,
    show_suppressed: bool,
    use_cache: bool,
    rule_filter: RuleFilter,
    baseline: Option<Baseline>,
    write_baseline_path: Option<&'a Path>,
}

impl<'a> AnalyzeOptions<'a> {
    fn parse(args: &'a ParsedArgs, io: &CommandIo<'_>) -> Result<Self, String> {
        let format = OutputFormat::parse(args.option("format"))?;
        let group_by = parse_group_by(args.option("group-by"))?;
        let rule_filter = RuleFilter::parse(args.option("select"), args.option("ignore"), args.option("severity"))?;
        let baseline_path = args.option("baseline").map(Path::new);
        let write_baseline_path = args.option("write-baseline").map(Path::new);

        if baseline_path.is_some() && write_baseline_path.is_some() {
            return Err("Cannot combine '--baseline' and '--write-baseline'.".to_string());
        }

        let baseline = baseline_path.map(Baseline::load).transpose()?;

        Ok(Self {
            format,
            color: io.color && !args.has_flag("no-color"),
            group_by,
            show_snippets: args.has_flag("show-snippets"),
            show_suppressed: args.has_flag("show-suppressed"),
            use_cache: !args.has_flag("no-cache"),
            rule_filter,
            baseline,
            write_baseline_path,
        })
    }
}

fn run_analysis(
    suite: &CompiledSuite,
    target_dir: &Path,
    cache: Option<&AnalysisCache>,
    rule_filter: &RuleFilter,
    io: &mut CommandIo<'_>,
) -> Option<(SourceTable, Vec<Diagnostic>, Vec<SuppressedDiagnostic>)> {
    if let Some(cache) = cache {
        let discovered = match discover_sources(suite, target_dir) {
            Ok(items) => items,
            Err(message) => {
                io.write_error(&message);
                return None;
            }
        };
        match run_suite_cached(suite, &discovered, cache, rule_filter) {
            Ok(outcome) => return Some(outcome),
            Err(RunFailure::Io(message)) => {
                io.write_error(&message);
                return None;
            }
            Err(RunFailure::Eval { files, errors }) => {
                write_eval_errors(&errors, &files, &suite.interner, io);
                return None;
            }
        }
    }

    let files = match load_sources(suite, target_dir) {
        Ok(table) => table,
        Err(message) => {
            io.write_error(&message);
            return None;
        }
    };
    match run_suite_detailed(suite, &files, None, None, rule_filter) {
        Ok((diagnostics, suppressed)) => Some((files, diagnostics, suppressed)),
        Err(errors) => {
            write_eval_errors(&errors, &files, &suite.interner, io);
            None
        }
    }
}

fn save_baseline(
    path: &Path,
    format: OutputFormat,
    diagnostics: &[Diagnostic],
    files: &SourceTable,
    interner: &Interner,
    io: &mut CommandIo<'_>,
) -> ExitCode {
    let snapshot = Baseline::from_diagnostics(diagnostics, files, interner);
    if let Err(message) = snapshot.save(path) {
        io.write_error(&message);
        return ExitCode::FAILURE;
    }
    if format == OutputFormat::Text {
        let _ = writeln!(
            io.stdout,
            "Wrote baseline with {} finding(s) to '{}'.",
            diagnostics.len(),
            path.display()
        );
    }

    ExitCode::SUCCESS
}

struct AnalysisReport<'a> {
    loaded: &'a crate::definition::LoadedDefinition,
    diagnostics: &'a [Diagnostic],
    suppressed_entries: &'a [SuppressedDiagnostic],
    files: &'a SourceTable,
    target_dir: &'a Path,
    counts: &'a SeverityCounts,
    notes: SummaryNotes,
    elapsed: Duration,
    opts: &'a AnalyzeOptions<'a>,
}

fn emit_analysis_report(report: &AnalysisReport<'_>, io: &mut CommandIo<'_>) {
    let suite = &report.loaded.suite;
    let opts = report.opts;
    if opts.format == OutputFormat::Text {
        render_output(
            report.diagnostics,
            report.files,
            &suite.interner,
            report.counts,
            report.notes,
            report.elapsed,
            opts.group_by,
            FindingOptions {
                color: opts.color,
                show_snippets: opts.show_snippets,
            },
            io,
        );
        if opts.show_suppressed && !report.suppressed_entries.is_empty() {
            render_suppressed(report.suppressed_entries, report.files, &suite.interner, opts.color, io);
        }
        return;
    }

    if opts.format == OutputFormat::Github {
        let workspace = std::env::var_os("GITHUB_WORKSPACE");
        let prefix = github_path_prefix(workspace.as_deref().map(Path::new), report.target_dir);
        let body = format_github(report.diagnostics, report.files, &suite.interner, prefix.as_deref());
        if !body.is_empty() {
            let _ = writeln!(io.stdout, "{body}");
        }
        let _ = writeln!(
            io.stdout,
            "{}",
            format_summary(report.files.len(), report.counts, report.notes, report.elapsed, false)
        );
        return;
    }

    let rule_tags = matches!(opts.format, OutputFormat::Sarif | OutputFormat::Html).then(|| collect_rule_tags(suite));
    let playground_json = (opts.format == OutputFormat::Html).then(|| {
        build_playground_bundles(report.loaded, report.diagnostics, report.files, Some(report.target_dir)).to_json()
    });
    let options = ReportOptions {
        show_snippets: opts.show_snippets,
        rule_tags: rule_tags.as_ref(),
        playground_bundles: playground_json.as_deref(),
    };
    let rendered = match opts.format {
        OutputFormat::Json => format_json(report.diagnostics, report.files, &suite.interner),
        OutputFormat::Sarif => format_sarif(report.diagnostics, report.files, &suite.interner, options),
        OutputFormat::Html => format_html(report.diagnostics, report.files, &suite.interner, options),
        OutputFormat::Text | OutputFormat::Github => unreachable!(),
    };
    let _ = writeln!(io.stdout, "{rendered}");
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GroupBy {
    File,
    Diagnostic,
}

fn parse_group_by(value: Option<&str>) -> Result<GroupBy, String> {
    match value {
        None | Some("file") => Ok(GroupBy::File),
        Some("diagnostic") => Ok(GroupBy::Diagnostic),
        Some(other) => Err(format!(
            "Invalid value for '--group-by': '{other}'. Expected 'file' or 'diagnostic'."
        )),
    }
}

#[derive(Clone, Copy)]
struct FindingOptions {
    color: bool,
    show_snippets: bool,
}

struct SeverityCounts {
    errors: usize,
    warnings: usize,
    info: usize,
}

struct DiscoveredFile {
    path: std::path::PathBuf,
    relative: String,
    meta: FileMeta,
}

enum RunFailure {
    Io(String),
    Eval { files: SourceTable, errors: Vec<EvalError> },
}

struct PlanGlobMatcher {
    includes: Vec<CompiledGlob>,
    excludes: Vec<CompiledGlob>,
}

impl PlanGlobMatcher {
    fn from_plans(plans: &[SourcePlan]) -> Vec<Self> {
        plans
            .iter()
            .map(|plan| Self {
                includes: plan.includes.iter().map(|pattern| CompiledGlob::new(pattern)).collect(),
                excludes: plan.excludes.iter().map(|pattern| CompiledGlob::new(pattern)).collect(),
            })
            .collect()
    }

    fn may_match_dir_entry(&self, dir: &[&str], entry: &str) -> bool {
        self.includes.iter().any(|glob| glob.may_match_dir_entry(dir, entry))
            && !self.excludes.iter().any(|glob| glob.excludes_subtree_entry(dir, entry))
    }

    fn matches_entry(&self, dir: &[&str], entry: &str) -> bool {
        self.includes.iter().any(|glob| glob.matches_entry(dir, entry))
            && !self.excludes.iter().any(|glob| glob.matches_entry(dir, entry))
    }
}

fn discover_sources(suite: &CompiledSuite, root: &Path) -> Result<Vec<DiscoveredFile>, String> {
    let matchers = PlanGlobMatcher::from_plans(&suite.plans);
    let paths = collect_files_matching_entries(
        root,
        |dir, entry| matchers.iter().any(|matcher| matcher.may_match_dir_entry(dir, entry)),
        |dir, entry| matchers.iter().any(|matcher| matcher.matches_entry(dir, entry)),
    )
    .map_err(|err| format!("Cannot scan '{}': {err}.", root.display()))?;

    let mut discovered = Vec::with_capacity(paths.len());
    for path in paths {
        let metadata = fs::metadata(&path).map_err(|err| format!("Cannot stat '{}': {err}.", path.display()))?;
        let relative = relative_display(root, &path);
        discovered.push(DiscoveredFile {
            path,
            relative,
            meta: FileMeta::from_metadata(&metadata),
        });
    }

    Ok(discovered)
}

fn write_eval_errors(errors: &[EvalError], files: &SourceTable, interner: &Interner, io: &mut CommandIo<'_>) {
    for err in errors {
        let location = files
            .iter()
            .find(|file| file.path() == err.file_path)
            .map(|file| {
                let pos = file.position(err.span.start);
                format!("{}@{}:{}", err.file_path, pos.line, pos.column)
            })
            .unwrap_or_else(|| err.file_path.clone());
        let subject = err.display_subject(interner);
        io.write_error(&format!("{location}: {subject}: {}", err.message));
    }
}

pub(super) fn load_sources(suite: &CompiledSuite, root: &Path) -> Result<SourceTable, String> {
    let matchers = PlanGlobMatcher::from_plans(&suite.plans);
    let paths = collect_files_matching_entries(
        root,
        |dir, entry| matchers.iter().any(|matcher| matcher.may_match_dir_entry(dir, entry)),
        |dir, entry| matchers.iter().any(|matcher| matcher.matches_entry(dir, entry)),
    )
    .map_err(|err| format!("Cannot scan '{}': {err}.", root.display()))?;

    let mut table = SourceTable::new();

    for path in paths {
        let relative = relative_display(root, &path);
        let content = fs::read_to_string(&path).map_err(|err| format!("Cannot read '{}': {err}.", path.display()))?;
        table.add(relative, content);
    }

    Ok(table)
}

fn relative_display(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn github_path_prefix(workspace: Option<&Path>, target_dir: &Path) -> Option<String> {
    let workspace = workspace.filter(|path| !path.as_os_str().is_empty())?;
    let workspace = fs::canonicalize(workspace).ok()?;
    let target = fs::canonicalize(target_dir).ok()?;
    let relative = target.strip_prefix(&workspace).ok()?;
    if relative.as_os_str().is_empty() {
        return None;
    }

    Some(relative.to_string_lossy().replace('\\', "/"))
}

/// Minimum matching files before spawning worker threads for a source plan.
const MIN_PARALLEL_FILES: usize = 16;

fn default_worker_count(file_count: usize) -> usize {
    if file_count < MIN_PARALLEL_FILES {
        return 1;
    }

    thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .min(file_count)
        .max(1)
}

#[cfg(test)]
fn run_suite_with_workers(
    suite: &CompiledSuite,
    sources: &SourceTable,
    worker_override: Option<usize>,
    cache: Option<&AnalysisCache>,
    rule_filter: &RuleFilter,
) -> Result<(Vec<Diagnostic>, usize), Vec<EvalError>> {
    run_suite_detailed(suite, sources, worker_override, cache, rule_filter)
        .map(|(diagnostics, suppressed)| (diagnostics, suppressed.len()))
}

struct CrossFlags {
    has_cross_computed: bool,
    has_deferred_rules: bool,
    has_cross_plan: bool,
    has_joins: bool,
    has_groups: bool,
    has_queries: bool,
    has_require_any: bool,
}

impl CrossFlags {
    fn from_suite(suite: &CompiledSuite) -> Self {
        Self {
            has_cross_computed: suite.plans.iter().any(SourcePlan::has_cross_computed),
            has_deferred_rules: suite
                .plans
                .iter()
                .any(|plan| plan.fact_rules.iter().any(|rule| rule.deferred)),
            has_cross_plan: !suite.cross_plan.is_empty(),
            has_joins: !suite.joins.is_empty(),
            has_groups: !suite.groups.is_empty(),
            has_queries: !suite.queries.is_empty(),
            has_require_any: !suite.require_any.is_empty(),
        }
    }

    fn has_cross_source(&self) -> bool {
        self.has_cross_computed
            || self.has_deferred_rules
            || self.has_cross_plan
            || self.has_joins
            || self.has_groups
            || self.has_queries
            || self.has_require_any
    }
}

fn collect_live_after_cross(suite: &CompiledSuite) -> HashSet<(String, String)> {
    let mut live = HashSet::new();

    for plan in &suite.plans {
        let source = suite.interner.resolve(plan.name);
        for rule in &plan.unique_rules {
            live.insert((source.to_string(), rule.fact_name.clone()));
        }
        for rule in plan.fact_rules.iter().filter(|rule| rule.deferred) {
            live.insert((source.to_string(), rule.fact_name.clone()));
            if let Some(filter) = &rule.filter {
                collect_expr_fact_refs(filter, &mut live);
            }
        }
    }
    for rule in &suite.joins {
        live.insert((rule.left_source.clone(), rule.left_fact.clone()));
        live.insert((rule.right_source.clone(), rule.right_fact.clone()));
        for exemption in &rule.exemptions {
            match exemption {
                rspot_core::JoinExemption::Condition(expr) => collect_expr_fact_refs(expr, &mut live),
                rspot_core::JoinExemption::Related { source, fact, .. } => {
                    live.insert((source.clone(), fact.clone()));
                }
            }
        }
    }
    for rule in &suite.groups {
        live.insert((rule.target_source.clone(), rule.target_fact.clone()));
        for count in &rule.counts {
            live.insert((count.source.clone(), count.fact.clone()));
        }
        collect_expr_fact_refs(&rule.filter, &mut live);
    }
    for rule in &suite.queries {
        live.insert((rule.source.clone(), rule.fact.clone()));
        if let Some(filter) = &rule.filter {
            collect_expr_fact_refs(filter, &mut live);
        }
    }
    for rule in &suite.require_any {
        live.insert((rule.source.clone(), rule.fact.clone()));
    }

    live
}

fn evaluate_cross_rules(
    suite: &CompiledSuite,
    flags: &CrossFlags,
    facts_by_source: &mut BTreeMap<String, Vec<FactInstance>>,
    diagnostics: &mut Vec<Diagnostic>,
    errors: &mut Vec<EvalError>,
) {
    if flags.has_cross_plan {
        let live_after_cross = collect_live_after_cross(suite);
        if let Err(found) = evaluate_cross_plan_with_liveness(
            &suite.cross_plan,
            &suite.plans,
            &suite.derives,
            facts_by_source,
            &live_after_cross,
        ) {
            errors.extend(found);
        }
    }

    if flags.has_cross_computed {
        for plan in &suite.plans {
            if !plan.unique_rules.is_empty() {
                let source_name = suite.interner.resolve(plan.name);
                if let Some(plan_facts) = facts_by_source.get(source_name) {
                    match evaluate_unique(plan, plan_facts) {
                        Ok(found) => diagnostics.extend(found),
                        Err(found) => errors.extend(found),
                    }
                }
            }
        }
    }

    if flags.has_deferred_rules {
        match evaluate_deferred_fact_rules(&suite.plans, &suite.interner, facts_by_source) {
            Ok(found) => diagnostics.extend(found),
            Err(found) => errors.extend(found),
        }
    }

    if flags.has_joins {
        match evaluate_joins(&suite.joins, facts_by_source) {
            Ok(found) => diagnostics.extend(found),
            Err(found) => errors.extend(found),
        }
    }

    if flags.has_groups {
        match evaluate_groups(&suite.groups, facts_by_source) {
            Ok(found) => diagnostics.extend(found),
            Err(found) => errors.extend(found),
        }
    }

    if flags.has_queries {
        match evaluate_queries(&suite.queries, facts_by_source) {
            Ok(found) => diagnostics.extend(found),
            Err(found) => errors.extend(found),
        }
    }

    if flags.has_require_any {
        diagnostics.extend(evaluate_require_any(&suite.require_any, facts_by_source));
    }
}

fn run_suite_cached(
    suite: &CompiledSuite,
    discovered: &[DiscoveredFile],
    cache: &AnalysisCache,
    rule_filter: &RuleFilter,
) -> Result<(SourceTable, Vec<Diagnostic>, Vec<SuppressedDiagnostic>), RunFailure> {
    let mut diagnostics = Vec::new();
    let mut errors = Vec::new();
    let flags = CrossFlags::from_suite(suite);
    let has_cross_source = flags.has_cross_source();
    let mut facts_by_source: BTreeMap<String, Vec<FactInstance>> = BTreeMap::new();
    let texts: Vec<Mutex<Option<String>>> = (0..discovered.len()).map(|_| Mutex::new(None)).collect();
    let mut moved_evals: Vec<(usize, CacheOptions, SourceEval)> = Vec::new();

    for (plan_index, plan) in suite.plans.iter().enumerate() {
        let need_facts = has_cross_source || !plan.unique_rules.is_empty();
        let matching: Vec<usize> = discovered
            .iter()
            .enumerate()
            .filter_map(|(idx, file)| plan.matches_path(&file.relative).then_some(idx))
            .collect();
        let workers = default_worker_count(matching.len());
        let options = CacheOptions {
            plan_index,
            need_facts,
            symbol_count: suite.interner.len(),
        };
        let evaluation = CachedFileEvaluation {
            plan,
            cache,
            discovered,
            texts: &texts,
            options,
        };

        for (idx, outcome) in matching
            .iter()
            .copied()
            .zip(evaluate_cached_plan_files(evaluation, &matching, workers))
        {
            match outcome {
                Ok(eval) => moved_evals.push((idx, options, eval)),
                Err(CachedOutcomeErr::Io(message)) => return Err(RunFailure::Io(message)),
                Err(CachedOutcomeErr::Eval(found)) => errors.extend(found),
            }
        }
    }

    let live_paths: HashSet<&str> = discovered.iter().map(|item| item.relative.as_str()).collect();
    if cache.needs_flush(Some(&live_paths)) {
        let moved_refs: Vec<(&str, CacheOptions, &SourceEval)> = moved_evals
            .iter()
            .map(|(idx, opts, eval)| (discovered[*idx].relative.as_str(), *opts, eval))
            .collect();
        cache.flush_with_evals(Some(&live_paths), &moved_refs);
    }

    let mut by_plan: Vec<Vec<FactInstance>> = (0..suite.plans.len()).map(|_| Vec::new()).collect();
    for (_, opts, eval) in moved_evals {
        diagnostics.extend(eval.diagnostics);
        by_plan[opts.plan_index].extend(eval.facts);
    }
    for (plan_index, plan_facts) in by_plan.into_iter().enumerate() {
        let plan = &suite.plans[plan_index];
        if !flags.has_cross_computed && !plan.unique_rules.is_empty() {
            match evaluate_unique(plan, &plan_facts) {
                Ok(found) => diagnostics.extend(found),
                Err(found) => errors.extend(found),
            }
        }
        if has_cross_source {
            let source_name = suite.interner.resolve(plan.name).to_string();
            facts_by_source.insert(source_name, plan_facts);
        }
    }

    evaluate_cross_rules(suite, &flags, &mut facts_by_source, &mut diagnostics, &mut errors);

    if !errors.is_empty() {
        let files = build_source_table(discovered, texts);
        return Err(RunFailure::Eval { files, errors });
    }

    rule_filter.filter_diagnostics(&mut diagnostics, suite);
    load_diagnostic_texts(discovered, &texts, &diagnostics).map_err(RunFailure::Io)?;
    let files = build_source_table(discovered, texts);
    let suppressed = filter_suppressed_diagnostics_detailed(&mut diagnostics, &suite.plans, &files, &suite.interner);
    sort_diagnostics(&mut diagnostics, &files, &suite.interner);

    Ok((files, diagnostics, suppressed))
}

fn load_diagnostic_texts(
    discovered: &[DiscoveredFile],
    texts: &[Mutex<Option<String>>],
    diagnostics: &[Diagnostic],
) -> Result<(), String> {
    for diagnostic in diagnostics {
        let Some(location) = diagnostic.location else {
            continue;
        };
        let idx = location.source.0 as usize;
        let mut slot = texts[idx].lock().expect("text slot lock poisoned");
        if slot.is_none() {
            let path = &discovered[idx].path;
            let content =
                fs::read_to_string(path).map_err(|err| format!("Cannot read '{}': {err}.", path.display()))?;
            *slot = Some(content);
        }
    }

    Ok(())
}

fn build_source_table(discovered: &[DiscoveredFile], texts: Vec<Mutex<Option<String>>>) -> SourceTable {
    let mut table = SourceTable::new();
    for (item, slot) in discovered.iter().zip(texts) {
        let text = slot.into_inner().expect("text slot lock poisoned").unwrap_or_default();
        table.add(item.relative.clone(), text);
    }

    table
}

fn run_suite_detailed(
    suite: &CompiledSuite,
    sources: &SourceTable,
    worker_override: Option<usize>,
    cache: Option<&AnalysisCache>,
    rule_filter: &RuleFilter,
) -> Result<(Vec<Diagnostic>, Vec<SuppressedDiagnostic>), Vec<EvalError>> {
    let mut diagnostics = Vec::new();
    let mut errors = Vec::new();
    let flags = CrossFlags::from_suite(suite);
    let has_cross_source = flags.has_cross_source();
    let mut facts_by_source: BTreeMap<String, Vec<FactInstance>> = BTreeMap::new();

    for (plan_index, plan) in suite.plans.iter().enumerate() {
        let need_facts = has_cross_source || !plan.unique_rules.is_empty();
        let matching: Vec<&SourceFile> = sources.iter().filter(|file| plan.matches_path(file.path())).collect();
        let workers = worker_override
            .map(|count| count.clamp(1, matching.len().max(1)))
            .unwrap_or_else(|| default_worker_count(matching.len()));
        let mut plan_facts = Vec::new();

        let evaluation = FileEvaluation {
            plan,
            cache,
            options: CacheOptions {
                plan_index,
                need_facts,
                symbol_count: suite.interner.len(),
            },
        };
        for outcome in evaluate_plan_files(evaluation, &matching, workers) {
            match outcome {
                Ok(eval) => {
                    diagnostics.extend(eval.diagnostics);
                    plan_facts.extend(eval.facts);
                }
                Err(found) => errors.extend(found),
            }
        }

        if !flags.has_cross_computed && !plan.unique_rules.is_empty() {
            match evaluate_unique(plan, &plan_facts) {
                Ok(found) => diagnostics.extend(found),
                Err(found) => errors.extend(found),
            }
        }

        if has_cross_source {
            let source_name = suite.interner.resolve(plan.name).to_string();
            facts_by_source.insert(source_name, plan_facts);
        }
    }

    if let Some(cache) = cache {
        cache.flush(None);
    }

    evaluate_cross_rules(suite, &flags, &mut facts_by_source, &mut diagnostics, &mut errors);

    if !errors.is_empty() {
        return Err(errors);
    }

    rule_filter.filter_diagnostics(&mut diagnostics, suite);

    let suppressed = filter_suppressed_diagnostics_detailed(&mut diagnostics, &suite.plans, sources, &suite.interner);

    sort_diagnostics(&mut diagnostics, sources, &suite.interner);

    Ok((diagnostics, suppressed))
}

fn render_suppressed(
    entries: &[SuppressedDiagnostic],
    sources: &SourceTable,
    interner: &Interner,
    color: bool,
    io: &mut CommandIo<'_>,
) {
    let header = Style::new().bold();
    let dim = Style::new().fg(Color::BrightBlack);
    let mut table = Table::new().column_gap(2).headers([
        header.paint("RULE", color),
        header.paint("LOCATION", color),
        header.paint("REASON", color),
    ]);

    for entry in entries {
        let Some(loc) = entry.diagnostic.location else {
            continue;
        };
        let file = sources.get(loc.source);
        let pos = file.position(loc.span.start);
        let rule = interner.resolve(entry.diagnostic.rule_id).to_string();
        let location = format!("{}@{}:{}", file.path(), pos.line, pos.column);
        let reason = entry
            .suppression
            .reason
            .clone()
            .unwrap_or_else(|| format!("spot:ignore at line {}", entry.suppression.line));
        table.row([rule, location, dim.paint(&reason, color)]);
    }

    let _ = writeln!(
        io.stdout,
        "\n{}\n{}",
        header.paint("Suppressed findings", color),
        table.render()
    );
}

struct CachedFileEvaluation<'a> {
    plan: &'a SourcePlan,
    cache: &'a AnalysisCache,
    discovered: &'a [DiscoveredFile],
    texts: &'a [Mutex<Option<String>>],
    options: CacheOptions,
}

enum CachedOutcomeErr {
    Io(String),
    Eval(Vec<EvalError>),
}

impl CachedFileEvaluation<'_> {
    fn evaluate(&self, idx: usize) -> Result<SourceEval, CachedOutcomeErr> {
        let item = &self.discovered[idx];
        let source_id = SourceId(u32::try_from(idx).expect("source table exceeds u32::MAX"));
        let cached_text = self.texts[idx].lock().expect("text slot lock poisoned").clone();

        if cached_text.is_none()
            && let Some(eval) = self
                .cache
                .try_take_fast(source_id, &item.relative, item.meta, self.options)
        {
            return Ok(eval);
        }

        let (text, meta) = match cached_text {
            Some(text) => (text, item.meta),
            None => {
                let loaded = read_file_with_meta(&item.path)
                    .map_err(|err| CachedOutcomeErr::Io(format!("Cannot read '{}': {err}.", item.path.display())))?;
                *self.texts[idx].lock().expect("text slot lock poisoned") = Some(loaded.0.clone());
                loaded
            }
        };

        let mut single = SourceTable::new();
        let local_id = single.add(item.relative.clone(), text);
        let file = single.get(local_id);
        let eval = self
            .cache
            .evaluate_with_text(file, meta, self.options, || {
                evaluate_source_with_facts(self.plan, file, self.options.need_facts)
            })
            .map_err(CachedOutcomeErr::Eval)?;

        Ok(remap_source_id(eval, source_id))
    }
}

fn read_file_with_meta(path: &Path) -> std::io::Result<(String, FileMeta)> {
    use std::io::Read;

    let mut file = fs::File::open(path)?;
    let meta = FileMeta::from_metadata(&file.metadata()?);
    let mut text = String::new();
    file.read_to_string(&mut text)?;

    Ok((text, meta))
}

fn remap_source_id(mut eval: SourceEval, target: SourceId) -> SourceEval {
    for diagnostic in &mut eval.diagnostics {
        if let Some(location) = diagnostic.location.as_mut() {
            location.source = target;
        }
    }
    for fact in &mut eval.facts {
        fact.source_id = target;
    }

    eval
}

fn evaluate_cached_plan_files(
    evaluation: CachedFileEvaluation<'_>,
    indices: &[usize],
    workers: usize,
) -> Vec<Result<SourceEval, CachedOutcomeErr>> {
    if workers <= 1 || indices.len() <= 1 {
        return indices.iter().map(|&idx| evaluation.evaluate(idx)).collect();
    }

    let next_index = AtomicUsize::new(0);
    let mut indexed: Vec<(usize, Result<SourceEval, CachedOutcomeErr>)> = thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                let next_index = &next_index;
                let evaluation = &evaluation;
                scope.spawn(move || {
                    let mut local = Vec::new();
                    loop {
                        let pos = next_index.fetch_add(1, Ordering::Relaxed);
                        if pos >= indices.len() {
                            break;
                        }
                        let outcome = evaluation.evaluate(indices[pos]);
                        local.push((pos, outcome));
                    }
                    local
                })
            })
            .collect();

        let mut merged = Vec::with_capacity(indices.len());
        for handle in handles {
            merged.extend(handle.join().expect("analysis worker panicked"));
        }

        merged
    });

    indexed.sort_by_key(|(pos, _)| *pos);

    indexed.into_iter().map(|(_, outcome)| outcome).collect()
}

struct FileEvaluation<'a> {
    plan: &'a SourcePlan,
    cache: Option<&'a AnalysisCache>,
    options: CacheOptions,
}

impl FileEvaluation<'_> {
    fn evaluate(&self, file: &SourceFile) -> Result<SourceEval, Vec<EvalError>> {
        let meta = FileMeta {
            len: file.text().len() as u64,
            mtime: None,
        };
        match self.cache {
            Some(cache) => cache.evaluate_with_text(file, meta, self.options, || {
                evaluate_source_with_facts(self.plan, file, self.options.need_facts)
            }),
            None => evaluate_source_with_facts(self.plan, file, self.options.need_facts),
        }
    }
}

fn evaluate_plan_files(
    evaluation: FileEvaluation<'_>,
    files: &[&SourceFile],
    workers: usize,
) -> Vec<Result<SourceEval, Vec<EvalError>>> {
    if workers <= 1 || files.len() <= 1 {
        return files.iter().map(|file| evaluation.evaluate(file)).collect();
    }

    // Pull file indices dynamically across scoped threads, then re-sort by index
    // so downstream facts, errors, and diagnostics match sequential order exactly.
    let next_index = AtomicUsize::new(0);
    let mut indexed: Vec<(usize, Result<SourceEval, Vec<EvalError>>)> = thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                let next_index = &next_index;
                let evaluation = &evaluation;
                scope.spawn(move || {
                    let mut local = Vec::new();

                    loop {
                        let idx = next_index.fetch_add(1, Ordering::Relaxed);
                        if idx >= files.len() {
                            break;
                        }

                        let outcome = evaluation.evaluate(files[idx]);
                        local.push((idx, outcome));
                    }

                    local
                })
            })
            .collect();

        let mut merged = Vec::with_capacity(files.len());

        for handle in handles {
            merged.extend(handle.join().expect("analysis worker panicked"));
        }

        merged
    });

    indexed.sort_by_key(|(idx, _)| *idx);

    indexed.into_iter().map(|(_, outcome)| outcome).collect()
}

fn sort_diagnostics(diagnostics: &mut [Diagnostic], sources: &SourceTable, interner: &Interner) {
    diagnostics.sort_by(|a, b| {
        let key_a = a
            .location
            .map(|loc| (sources.get(loc.source).path(), loc.span.start, loc.span.end));
        let key_b = b
            .location
            .map(|loc| (sources.get(loc.source).path(), loc.span.start, loc.span.end));
        key_a
            .cmp(&key_b)
            .then_with(|| interner.resolve(a.rule_id).cmp(interner.resolve(b.rule_id)))
            .then_with(|| a.message.cmp(&b.message))
    });
}

fn count_severities(diagnostics: &[Diagnostic]) -> SeverityCounts {
    let mut counts = SeverityCounts {
        errors: 0,
        warnings: 0,
        info: 0,
    };

    for diagnostic in diagnostics {
        match diagnostic.severity {
            Severity::Error => counts.errors += 1,
            Severity::Warn => counts.warnings += 1,
            Severity::Info => counts.info += 1,
        }
    }

    counts
}

#[derive(Clone, Copy, Default)]
struct SummaryNotes {
    suppressed: usize,
    baselined: usize,
}

#[allow(clippy::too_many_arguments)]
fn render_output(
    diagnostics: &[Diagnostic],
    sources: &SourceTable,
    interner: &Interner,
    counts: &SeverityCounts,
    notes: SummaryNotes,
    elapsed: Duration,
    group_by: GroupBy,
    options: FindingOptions,
    io: &mut CommandIo<'_>,
) {
    if !diagnostics.is_empty() {
        let rendered = match group_by {
            GroupBy::File => format_grouped_by_file(diagnostics, sources, interner, options),
            GroupBy::Diagnostic => format_grouped_by_diagnostic(diagnostics, sources, interner, options),
        };
        let _ = writeln!(io.stdout, "{rendered}\n");
    }

    let _ = writeln!(
        io.stdout,
        "{}",
        format_summary(sources.len(), counts, notes, elapsed, options.color)
    );
}

fn format_grouped_by_file(
    diagnostics: &[Diagnostic],
    sources: &SourceTable,
    interner: &Interner,
    options: FindingOptions,
) -> String {
    let color = options.color;
    let mut groups: BTreeMap<&str, Vec<&Diagnostic>> = BTreeMap::new();

    for diagnostic in diagnostics {
        let path = diagnostic
            .location
            .map_or("Repository", |loc| sources.get(loc.source).path());
        groups.entry(path).or_default().push(diagnostic);
    }

    let bold = Style::new().bold();
    let detail_style = Style::new().fg(Color::BrightBlack);
    let mut sections = Vec::with_capacity(groups.len());

    for (path, items) in groups {
        let header = format!(
            "{} {}",
            bold.paint(path, color),
            detail_style.paint(&format!("({})", items.len()), color)
        );
        let mut table = Table::new().column_gap(1);

        for diagnostic in &items {
            let badge = severity_style(diagnostic.severity).paint(&format!("[{}]", diagnostic.severity), color);
            let location = match diagnostic.location {
                Some(loc) => {
                    let pos = sources.get(loc.source).position(loc.span.start);
                    format!("{}:{}", pos.line, pos.column)
                }
                None => String::new(),
            };
            let rule = interner.resolve(diagnostic.rule_id).to_string();
            let sep = detail_style.paint("-", color);
            let message = detail_style.paint(&diagnostic.message, color);

            table.row([badge, location, rule, sep, message]);
        }

        sections.push(format!(
            "{header}\n\n{}",
            indent_lines(&format_findings(&table, &items, sources, options), "  ")
        ));
    }

    sections.join("\n\n")
}

fn format_grouped_by_diagnostic(
    diagnostics: &[Diagnostic],
    sources: &SourceTable,
    interner: &Interner,
    options: FindingOptions,
) -> String {
    let color = options.color;
    let mut groups: BTreeMap<(u8, &str, Severity), Vec<&Diagnostic>> = BTreeMap::new();

    for diagnostic in diagnostics {
        let rule = interner.resolve(diagnostic.rule_id);
        let key = (severity_rank(diagnostic.severity), rule, diagnostic.severity);
        groups.entry(key).or_default().push(diagnostic);
    }

    let bold = Style::new().bold();
    let detail_style = Style::new().fg(Color::BrightBlack);
    let mut sections = Vec::with_capacity(groups.len());

    for ((_, rule, severity), items) in groups {
        let badge = severity_style(severity).paint(&format!("[{severity}]"), color);
        let header = format!(
            "{badge} {} {}",
            bold.paint(rule, color),
            detail_style.paint(&format!("({})", items.len()), color)
        );
        let mut table = Table::new().column_gap(1);

        for diagnostic in &items {
            let location = match diagnostic.location {
                Some(loc) => {
                    let file = sources.get(loc.source);
                    let pos = file.position(loc.span.start);
                    format!("{}@{}:{}", file.path(), pos.line, pos.column)
                }
                None => "Repository".to_string(),
            };
            let sep = detail_style.paint("-", color);
            let message = detail_style.paint(&diagnostic.message, color);

            table.row([location, sep, message]);
        }

        sections.push(format!(
            "{header}\n\n{}",
            indent_lines(&format_findings(&table, &items, sources, options), "  ")
        ));
    }

    sections.join("\n\n")
}

fn format_findings(table: &Table, items: &[&Diagnostic], sources: &SourceTable, options: FindingOptions) -> String {
    let rendered = table.render();
    if !options.show_snippets {
        return rendered;
    }
    let mut rows = rendered.split('\n');
    let mut blocks = Vec::new();

    for diagnostic in items {
        let heading = rows
            .by_ref()
            .take(diagnostic.message.split('\n').count())
            .collect::<Vec<_>>()
            .join("\n");
        let Some(location) = diagnostic.location else {
            blocks.push(heading);
            continue;
        };
        let snippet = format_snippet(diagnostic, sources.get(location.source), options.color);
        blocks.push(format!("{heading}\n\n{}", indent_lines(&snippet, "  ")));
    }

    blocks.join("\n\n")
}

fn severity_rank(severity: Severity) -> u8 {
    match severity {
        Severity::Error => 0,
        Severity::Warn => 1,
        Severity::Info => 2,
    }
}

fn indent_lines(text: &str, prefix: &str) -> String {
    text.lines()
        .map(|line| {
            if line.is_empty() {
                String::new()
            } else {
                format!("{prefix}{line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn format_summary(
    file_count: usize,
    counts: &SeverityCounts,
    notes: SummaryNotes,
    elapsed: Duration,
    color: bool,
) -> String {
    let errors = format_count(counts.errors, "error(s)", Severity::Error, color);
    let warnings = format_count(counts.warnings, "warning(s)", Severity::Warn, color);
    let info = format_count(counts.info, "info", Severity::Info, color);
    let mut parts = Vec::new();
    if notes.suppressed > 0 {
        parts.push(format!("{} suppressed", notes.suppressed));
    }
    if notes.baselined > 0 {
        parts.push(format!("{} baselined", notes.baselined));
    }
    let note = if parts.is_empty() {
        String::new()
    } else {
        format!(" ({})", parts.join(", "))
    };

    format!(
        "Analyzed {file_count} file(s): {errors}, {warnings}, {info}{note} - Analysis took {:.3} seconds.",
        elapsed.as_secs_f64()
    )
}

fn format_count(count: usize, label: &str, severity: Severity, color: bool) -> String {
    let text = format!("{count} {label}");

    if count > 0 {
        severity_style(severity).paint(&text, color)
    } else {
        Style::new().fg(Color::BrightBlack).paint(&text, color)
    }
}

fn severity_style(severity: Severity) -> Style {
    match severity {
        Severity::Error => Style::new().bold().fg(Color::Red),
        Severity::Warn => Style::new().bold().fg(Color::Yellow),
        Severity::Info => Style::new().fg(Color::Cyan),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use rspot_core::{
        Diagnostic, Interner, Severity, SourceTable, Span, lower_cross_fact_plan, lower_derived_rules,
        lower_group_rules_with_derived, lower_join_rules_with_derived, lower_query_rules, lower_source,
        parse_definition_file,
    };

    use super::{
        FindingOptions, GroupBy, SeverityCounts, SummaryNotes, default_worker_count, format_grouped_by_diagnostic,
        format_grouped_by_file, format_summary, parse_group_by, run_suite_with_workers,
    };
    use crate::definition::CompiledSuite;

    fn compile_suite(definition: &str) -> CompiledSuite {
        let ast = parse_definition_file(definition).unwrap();
        let mut interner = Interner::new();
        let mut plans = Vec::new();

        for source_ast in ast.all_sources() {
            plans.push(lower_source(source_ast, &mut interner).unwrap());
        }

        let derives = lower_derived_rules(&ast.derive_rules, &plans, &interner).unwrap();
        let cross_plan = lower_cross_fact_plan(&plans, &derives, &interner).unwrap();
        let joins = lower_join_rules_with_derived(&ast.join_rules, &plans, &derives, &mut interner).unwrap();
        let groups = lower_group_rules_with_derived(&ast.group_rules, &plans, &derives, &mut interner).unwrap();
        let queries = lower_query_rules(&ast.query_rules, &plans, &derives, &mut interner).unwrap();
        let require_any =
            rspot_core::lower_require_any_rules(&ast.require_any_rules, &plans, &derives, &mut interner).unwrap();

        CompiledSuite {
            defines: Vec::new(),
            file_sets: Vec::new(),
            expansions: Vec::new(),
            plans,
            derives,
            cross_plan,
            joins,
            groups,
            queries,
            require_any,
            interner,
        }
    }

    fn diagnostic_keys(diagnostics: &[Diagnostic], sources: &SourceTable, interner: &Interner) -> Vec<String> {
        diagnostics
            .iter()
            .map(|d| {
                let loc = match d.location {
                    Some(loc) => format!(
                        "{}@{}..{}",
                        sources.get(loc.source).path(),
                        loc.span.start,
                        loc.span.end
                    ),
                    None => "Repository".to_string(),
                };
                format!("{loc}:{:?}:{}:{}", d.severity, interner.resolve(d.rule_id), d.message)
            })
            .collect()
    }

    #[test]
    fn default_worker_count_small_batch_returns_one() {
        // Arrange.
        let file_count = 15;

        // Act.
        let workers = default_worker_count(file_count);

        // Assert.
        assert_eq!(workers, 1);
    }

    #[test]
    fn default_worker_count_large_batch_stays_within_bounds() {
        // Arrange.
        let file_count = 64;

        // Act.
        let workers = default_worker_count(file_count);

        // Assert.
        assert!((1..=file_count).contains(&workers));
    }

    #[test]
    fn run_suite_with_workers_matches_sequential_diagnostics() {
        // Arrange.
        let suite = compile_suite(
            r#"
source App from "src/**/*.app" {
  fact Route match "route" path:str
  error NO_TODO forbid "TODO" message "Remove TODO."
  warn SHORT_ROUTE for each r in Route where r.path.unquote() == "/a" message "Short route '{r.path}'."
  error DUP_ROUTE unique Route by (path) message "Duplicate route '{path}'."
}
source Doc from "docs/**/*.doc" {
  fact Entry match "doc" path:str
}
warn MISSING_DOC require App.Route matching Doc.Entry on (path) message "Missing doc for '{path}'."
"#,
        );
        let mut sources = SourceTable::new();
        for idx in (0..24).rev() {
            let route = if idx % 6 == 0 {
                "/a".to_string()
            } else {
                format!("/r{idx:02}")
            };
            let todo = if idx % 3 == 0 { "\nTODO" } else { "" };
            sources.add(format!("src/file_{idx:02}.app"), format!("route \"{route}\"{todo}"));
            if idx % 2 == 0 {
                sources.add(format!("docs/file_{idx:02}.doc"), format!("doc \"{route}\""));
            }
        }

        // Act.
        let (sequential, _) =
            run_suite_with_workers(&suite, &sources, Some(1), None, &super::RuleFilter::default()).unwrap();
        let (parallel, _) =
            run_suite_with_workers(&suite, &sources, Some(4), None, &super::RuleFilter::default()).unwrap();

        // Assert.
        assert_eq!(
            diagnostic_keys(&parallel, &sources, &suite.interner),
            diagnostic_keys(&sequential, &sources, &suite.interner)
        );
    }

    #[test]
    fn run_suite_with_workers_matches_sequential_errors() {
        // Arrange.
        let suite = compile_suite(
            r#"
source Txt from "**/*.txt" {
  error BAD_CMP forbid "x" where true < false message "Broken rule."
}
"#,
        );
        let mut sources = SourceTable::new();
        for idx in (0..20).rev() {
            sources.add(format!("dir/f_{idx:02}.txt"), "x");
        }

        // Act.
        let sequential: Vec<String> =
            run_suite_with_workers(&suite, &sources, Some(1), None, &super::RuleFilter::default())
                .unwrap_err()
                .into_iter()
                .map(|e| format!("{}:{}:{}", e.file_path, e.span.start, e.message))
                .collect();
        let parallel: Vec<String> =
            run_suite_with_workers(&suite, &sources, Some(4), None, &super::RuleFilter::default())
                .unwrap_err()
                .into_iter()
                .map(|e| format!("{}:{}:{}", e.file_path, e.span.start, e.message))
                .collect();

        // Assert.
        assert_eq!(parallel, sequential);
    }

    #[test]
    fn parse_group_by_defaults_to_file() {
        // Arrange.
        let value = None;

        // Act.
        let mode = parse_group_by(value).unwrap();

        // Assert.
        assert_eq!(mode, GroupBy::File);
    }

    #[test]
    fn parse_group_by_accepts_diagnostic_mode() {
        // Arrange.
        let value = Some("diagnostic");

        // Act.
        let mode = parse_group_by(value).unwrap();

        // Assert.
        assert_eq!(mode, GroupBy::Diagnostic);
    }

    #[test]
    fn parse_group_by_rejects_unknown_value() {
        // Arrange.
        let value = Some("line");

        // Act.
        let err = parse_group_by(value).unwrap_err();

        // Assert.
        assert_eq!(
            err,
            "Invalid value for '--group-by': 'line'. Expected 'file' or 'diagnostic'."
        );
    }

    #[test]
    fn format_grouped_by_file_groups_and_dims_descriptions() {
        // Arrange.
        let mut sources = SourceTable::new();
        let source = sources.add("app.rego", "input\nother");
        let mut interner = Interner::new();
        let diagnostics = [
            Diagnostic {
                rule_id: interner.intern("REQ"),
                severity: Severity::Error,
                location: Some(rspot_core::DiagnosticLocation {
                    source,
                    span: Span::new(0, 5),
                }),
                message: "Missing check.".to_string(),
                why: None,
            },
            Diagnostic {
                rule_id: interner.intern("HINT"),
                severity: Severity::Warn,
                location: Some(rspot_core::DiagnosticLocation {
                    source,
                    span: Span::new(6, 11),
                }),
                message: "Check style.".to_string(),
                why: None,
            },
        ];

        // Act.
        let rendered = format_grouped_by_file(
            &diagnostics,
            &sources,
            &interner,
            FindingOptions {
                color: true,
                show_snippets: true,
            },
        );

        // Assert.
        assert_eq!(
            rendered,
            concat!(
                "\x1b[1mapp.rego\x1b[0m \x1b[90m(2)\x1b[0m\n\n",
                "  \x1b[1;31m[Error]\x1b[0m 1:1 REQ  \x1b[90m-\x1b[0m \x1b[90mMissing check.\x1b[0m\n\n",
                "    \x1b[90m1 |\x1b[0m input\n",
                "      | \x1b[1;31m^^^^^\x1b[0m\n\n",
                "  \x1b[1;33m[Warn]\x1b[0m  2:1 HINT \x1b[90m-\x1b[0m \x1b[90mCheck style.\x1b[0m\n\n",
                "    \x1b[90m2 |\x1b[0m other\n",
                "      | \x1b[1;33m^^^^^\x1b[0m"
            )
        );
    }

    #[test]
    fn format_grouped_by_diagnostic_orders_errors_before_warnings() {
        // Arrange.
        let mut sources = SourceTable::new();
        let first = sources.add("a.rego", "x");
        let second = sources.add("b.rego", "y");
        let mut interner = Interner::new();
        let diagnostics = [
            Diagnostic {
                rule_id: interner.intern("STYLE"),
                severity: Severity::Warn,
                location: Some(rspot_core::DiagnosticLocation {
                    source: first,
                    span: Span::new(0, 1),
                }),
                message: "Warn msg.".to_string(),
                why: None,
            },
            Diagnostic {
                rule_id: interner.intern("REQ"),
                severity: Severity::Error,
                location: Some(rspot_core::DiagnosticLocation {
                    source: second,
                    span: Span::new(0, 1),
                }),
                message: "Error msg.".to_string(),
                why: None,
            },
        ];

        // Act.
        let rendered = format_grouped_by_diagnostic(
            &diagnostics,
            &sources,
            &interner,
            FindingOptions {
                color: false,
                show_snippets: true,
            },
        );

        // Assert.
        assert_eq!(
            rendered,
            concat!(
                "[Error] REQ (1)\n\n",
                "  b.rego@1:1 - Error msg.\n\n    1 | y\n      | ^\n\n",
                "[Warn] STYLE (1)\n\n",
                "  a.rego@1:1 - Warn msg.\n\n    1 | x\n      | ^"
            )
        );
    }

    #[test]
    fn format_summary_without_color_emits_plain_text() {
        // Arrange.
        let counts = SeverityCounts {
            errors: 1,
            warnings: 2,
            info: 3,
        };

        // Act.
        let line = format_summary(156, &counts, SummaryNotes::default(), Duration::from_millis(422), false);

        // Assert.
        assert_eq!(
            line,
            "Analyzed 156 file(s): 1 error(s), 2 warning(s), 3 info - Analysis took 0.422 seconds."
        );
    }

    #[test]
    fn format_summary_with_nonzero_counts_styles_each_severity() {
        // Arrange.
        let counts = SeverityCounts {
            errors: 1,
            warnings: 2,
            info: 3,
        };

        // Act.
        let line = format_summary(156, &counts, SummaryNotes::default(), Duration::from_millis(422), true);

        // Assert.
        assert_eq!(
            line,
            concat!(
                "Analyzed 156 file(s): ",
                "\x1b[1;31m1 error(s)\x1b[0m, ",
                "\x1b[1;33m2 warning(s)\x1b[0m, ",
                "\x1b[36m3 info\x1b[0m ",
                "- Analysis took 0.422 seconds."
            )
        );
    }

    #[test]
    fn format_summary_with_zero_counts_dims_counts() {
        // Arrange.
        let counts = SeverityCounts {
            errors: 0,
            warnings: 0,
            info: 0,
        };

        // Act.
        let line = format_summary(10, &counts, SummaryNotes::default(), Duration::from_millis(12), true);

        // Assert.
        assert_eq!(
            line,
            concat!(
                "Analyzed 10 file(s): ",
                "\x1b[90m0 error(s)\x1b[0m, ",
                "\x1b[90m0 warning(s)\x1b[0m, ",
                "\x1b[90m0 info\x1b[0m ",
                "- Analysis took 0.012 seconds."
            )
        );
    }
}
