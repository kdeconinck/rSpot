// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Handler for the `rspot analyze <def> <dir>` subcommand.
mod discovery;
mod fix;
mod render;
mod runner;
#[cfg(test)]
mod tests;

use std::fs;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use rspot_cmd::{ArgSpec, Command, CommandIo, CommandSpec, FlagSpec, ParsedArgs};
use rspot_core::{Diagnostic, EvalError, Interner, SourceTable, SuppressedDiagnostic};

use crate::baseline::Baseline;
use crate::cache::AnalysisCache;
use crate::definition::{CompiledSuite, LoadedDefinition, load_definition};
use crate::filter::{RuleFilter, collect_rule_tags};
use crate::machine_output::{
    OutputFormat, ReportOptions, format_github, format_html, format_json_with_fixes, format_sarif,
};

use crate::playground_bundle::build_playground_bundles;

use discovery::discover_sources;
pub(super) use discovery::load_sources;
use fix::{FixSummary, run_fix_and_analyze};
use render::{
    FindingOptions, SeverityCounts, SummaryNotes, TextReport, count_severities, format_summary, render_output,
    render_suppressed,
};

use runner::{RunFailure, run_suite_cached, run_suite_detailed};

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
            .flag(FlagSpec::option("group-by", "Group text findings by 'diagnostic' (default) or 'file'.").short('g'))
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
            .flag(FlagSpec::flag(
                "fix",
                "Automatically apply safe rule fixes to matching files.",
            ))
            .flag(FlagSpec::flag("no-cache", "Bypass analysis cache reads and writes."))
            .flag(FlagSpec::flag("no-color", "Disable ANSI color output.").short('n'))
    }

    fn run(&self, args: &ParsedArgs, io: &mut CommandIo<'_>) -> ExitCode {
        let Some((opts, loaded)) = load_analyze_inputs(args, io) else {
            return ExitCode::FAILURE;
        };

        let target_dir = Path::new(&args.positionals()[1]);
        let started = Instant::now();
        let suite = &loaded.suite;
        let cache = opts.use_cache.then(|| AnalysisCache::new(target_dir, &loaded.text));
        let Some((fix_summary, files, mut diagnostics, suppressed_entries)) =
            execute_analyze(suite, target_dir, cache.as_ref(), &opts, io)
        else {
            return ExitCode::FAILURE;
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

        if opts.format == OutputFormat::Text && fix_summary.fixed_edits > 0 {
            let prefix = if opts.color { "  " } else { "" };

            let _ = writeln!(
                io.stdout,
                "{prefix}Fixed {} issue(s) in {} file(s).",
                fix_summary.fixed_edits, fix_summary.fixed_files
            );
        }

        if counts.errors > 0 {
            ExitCode::FAILURE
        } else {
            ExitCode::SUCCESS
        }
    }
}

fn load_analyze_inputs<'a>(
    args: &'a ParsedArgs,
    io: &mut CommandIo<'_>,
) -> Option<(AnalyzeOptions<'a>, LoadedDefinition)> {
    let opts = match AnalyzeOptions::parse(args, io) {
        Ok(opts) => opts,
        Err(message) => {
            io.write_error(&message);

            return None;
        }
    };

    io.color = opts.color;
    let def_path = Path::new(&args.positionals()[0]);

    match load_definition(def_path) {
        Ok(loaded) => Some((opts, loaded)),
        Err(message) => {
            io.write_error(&message);

            None
        }
    }
}

struct AnalyzeOptions<'a> {
    format: OutputFormat,
    color: bool,
    group_by: GroupBy,
    show_snippets: bool,
    show_suppressed: bool,
    apply_fixes: bool,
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
        let apply_fixes = args.has_flag("fix");
        let baseline_path = args.option("baseline").map(Path::new);
        let write_baseline_path = args.option("write-baseline").map(Path::new);

        if baseline_path.is_some() && write_baseline_path.is_some() {
            return Err("Cannot combine '--baseline' and '--write-baseline'.".to_string());
        }

        if apply_fixes && write_baseline_path.is_some() {
            return Err("Cannot combine '--fix' and '--write-baseline'.".to_string());
        }

        let baseline = baseline_path.map(Baseline::load).transpose()?;

        Ok(Self {
            format,
            color: io.color && !args.has_flag("no-color"),
            group_by,
            show_snippets: args.has_flag("show-snippets"),
            show_suppressed: args.has_flag("show-suppressed"),
            apply_fixes,
            use_cache: !args.has_flag("no-cache"),
            rule_filter,
            baseline,
            write_baseline_path,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GroupBy {
    File,
    Diagnostic,
}

fn parse_group_by(value: Option<&str>) -> Result<GroupBy, String> {
    match value {
        None | Some("diagnostic") => Ok(GroupBy::Diagnostic),
        Some("file") => Ok(GroupBy::File),
        Some(other) => Err(format!(
            "Invalid value for '--group-by': '{other}'. Expected 'file' or 'diagnostic'."
        )),
    }
}

fn execute_analyze(
    suite: &CompiledSuite,
    target_dir: &Path,
    cache: Option<&AnalysisCache>,
    opts: &AnalyzeOptions<'_>,
    io: &mut CommandIo<'_>,
) -> Option<(FixSummary, SourceTable, Vec<Diagnostic>, Vec<SuppressedDiagnostic>)> {
    if !opts.apply_fixes {
        let (files, diagnostics, suppressed) = run_analysis(suite, target_dir, cache, &opts.rule_filter, io)?;

        return Some((FixSummary::default(), files, diagnostics, suppressed));
    }

    let discovered = match discover_sources(suite, target_dir) {
        Ok(items) => items,
        Err(message) => {
            io.write_error(&message);

            return None;
        }
    };

    let result = run_fix_and_analyze(suite, &discovered, cache, opts, io)?;

    Some((result.summary, result.files, result.diagnostics, result.suppressed))
}

fn run_analysis(
    suite: &CompiledSuite,
    target_dir: &Path,
    cache: Option<&AnalysisCache>,
    rule_filter: &RuleFilter,
    io: &mut CommandIo<'_>,
) -> Option<(SourceTable, Vec<Diagnostic>, Vec<SuppressedDiagnostic>)> {
    if let Some(cache) = cache {
        return run_cached_analysis(suite, target_dir, cache, rule_filter, io);
    }

    run_uncached_analysis(suite, target_dir, rule_filter, io)
}

fn run_cached_analysis(
    suite: &CompiledSuite,
    target_dir: &Path,
    cache: &AnalysisCache,
    rule_filter: &RuleFilter,
    io: &mut CommandIo<'_>,
) -> Option<(SourceTable, Vec<Diagnostic>, Vec<SuppressedDiagnostic>)> {
    let discovered = match discover_sources(suite, target_dir) {
        Ok(items) => items,
        Err(message) => {
            io.write_error(&message);

            return None;
        }
    };

    match run_suite_cached(suite, &discovered, cache, rule_filter) {
        Ok(outcome) => Some(outcome),
        Err(RunFailure::Io(message)) => {
            io.write_error(&message);

            None
        }
        Err(RunFailure::Eval { files, errors }) => {
            write_eval_errors(&errors, &files, &suite.interner, io);

            None
        }
    }
}

fn run_uncached_analysis(
    suite: &CompiledSuite,
    target_dir: &Path,
    rule_filter: &RuleFilter,
    io: &mut CommandIo<'_>,
) -> Option<(SourceTable, Vec<Diagnostic>, Vec<SuppressedDiagnostic>)> {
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
        let prefix = if io.color { "  " } else { "" };

        let _ = writeln!(
            io.stdout,
            "{prefix}Wrote baseline with {} finding(s) to '{}'.",
            diagnostics.len(),
            path.display()
        );
    }

    ExitCode::SUCCESS
}

struct AnalysisReport<'a> {
    loaded: &'a LoadedDefinition,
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
    match report.opts.format {
        OutputFormat::Text => emit_text_report(report, io),
        OutputFormat::Github => emit_github_report(report, io),
        OutputFormat::Json | OutputFormat::Sarif | OutputFormat::Html => emit_machine_report(report, io),
    }
}

fn emit_text_report(report: &AnalysisReport<'_>, io: &mut CommandIo<'_>) {
    let suite = &report.loaded.suite;
    let opts = report.opts;

    render_output(
        &TextReport {
            diagnostics: report.diagnostics,
            sources: report.files,
            interner: &suite.interner,
            counts: report.counts,
            notes: report.notes,
            elapsed: report.elapsed,
            group_by: opts.group_by,
            options: FindingOptions {
                color: opts.color,
                show_snippets: opts.show_snippets,
            },
        },
        io,
    );

    if opts.show_suppressed && !report.suppressed_entries.is_empty() {
        render_suppressed(report.suppressed_entries, report.files, &suite.interner, opts.color, io);
    }
}

fn emit_github_report(report: &AnalysisReport<'_>, io: &mut CommandIo<'_>) {
    let workspace = std::env::var_os("GITHUB_WORKSPACE");
    let prefix = github_path_prefix(workspace.as_deref().map(Path::new), report.target_dir);
    let body = format_github(
        report.diagnostics,
        report.files,
        &report.loaded.suite.interner,
        prefix.as_deref(),
    );

    if !body.is_empty() {
        let _ = writeln!(io.stdout, "{body}");
    }

    let _ = writeln!(
        io.stdout,
        "{}",
        format_summary(report.files.len(), report.counts, report.notes, report.elapsed, false)
    );
}

fn emit_machine_report(report: &AnalysisReport<'_>, io: &mut CommandIo<'_>) {
    let suite = &report.loaded.suite;
    let opts = report.opts;
    let rule_tags = matches!(opts.format, OutputFormat::Sarif | OutputFormat::Html).then(|| collect_rule_tags(suite));
    let playground_json = (opts.format == OutputFormat::Html).then(|| {
        build_playground_bundles(report.loaded, report.diagnostics, report.files, Some(report.target_dir)).to_json()
    });
    let options = ReportOptions {
        show_snippets: opts.show_snippets,
        include_fixes: !opts.apply_fixes,
        rule_tags: rule_tags.as_ref(),
        playground_bundles: playground_json.as_deref(),
    };

    let rendered = match opts.format {
        OutputFormat::Json => {
            format_json_with_fixes(report.diagnostics, report.files, &suite.interner, !opts.apply_fixes)
        }
        OutputFormat::Sarif => format_sarif(report.diagnostics, report.files, &suite.interner, options),
        OutputFormat::Html => format_html(report.diagnostics, report.files, &suite.interner, options),
        OutputFormat::Text | OutputFormat::Github => unreachable!(),
    };

    let _ = writeln!(io.stdout, "{rendered}");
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
