// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parallel, cache-aware rule autofix runner that hands converged evaluations directly to reporting.
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use rspot_cmd::CommandIo;
use rspot_core::{
    Diagnostic, EvalError, SourceEval, SourceId, SourcePlan, SourceTable, Symbol, TextEdit, apply_edits,
    evaluate_source_with_facts, filter_suppressed_diagnostics,
};

use super::discovery::{DiscoveredFile, read_file_with_meta};
use super::runner::{
    MovedEval, RunFailure, default_worker_count, finalize_cached_analysis, need_facts_for_suite, remap_source_id,
};

use super::{AnalyzeOptions, write_eval_errors};
use crate::baseline::Baseline;
use crate::cache::{AnalysisCache, CacheOptions, FileMeta};
use crate::definition::CompiledSuite;
use crate::filter::RuleFilter;

const MAX_FIX_PASSES: usize = 10;

/// Aggregate summary of automatic fixes written during `rspot analyze --fix`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct FixSummary {
    pub(super) fixed_edits: usize,
    pub(super) fixed_files: usize,
    pub(super) conflicts: usize,
}

/// Output of running `--fix` and finalizing post-fix diagnostics in a single unified flow.
pub(super) struct FixAndAnalyzeResult {
    pub(super) summary: FixSummary,
    pub(super) files: SourceTable,
    pub(super) diagnostics: Vec<Diagnostic>,
    pub(super) suppressed: Vec<rspot_core::SuppressedDiagnostic>,
}

struct FixFileCtx<'a> {
    suite: &'a CompiledSuite,
    cache: Option<&'a AnalysisCache>,
    rule_filter: &'a RuleFilter,
    baseline: Option<&'a Baseline>,
    has_cross_source: bool,
    texts: &'a [Mutex<Option<String>>],
}

enum FileWorkOutcome {
    Done {
        evals: Vec<MovedEval>,
        applied: usize,
        wrote: bool,
        conflicts: usize,
        warning: Option<String>,
    },
    Io(String),
    Eval {
        table: SourceTable,
        errors: Vec<EvalError>,
    },
}

/// Runs autofixes in parallel (skipping clean cached files) and finalizes diagnostics without re-evaluating.
pub(super) fn run_fix_and_analyze(
    suite: &CompiledSuite,
    discovered: &[DiscoveredFile],
    cache: Option<&AnalysisCache>,
    opts: &AnalyzeOptions<'_>,
    io: &mut CommandIo<'_>,
) -> Option<FixAndAnalyzeResult> {
    let texts: Vec<Mutex<Option<String>>> = (0..discovered.len()).map(|_| Mutex::new(None)).collect();
    let ctx = FixFileCtx {
        suite,
        cache,
        rule_filter: &opts.rule_filter,
        baseline: opts.baseline.as_ref(),
        has_cross_source: need_facts_for_suite(suite),
        texts: &texts,
    };

    let outcomes = run_files_parallel(&ctx, discovered);
    let (summary, moved_evals) = match collect_outcomes(outcomes, &suite.interner, io) {
        Some(collected) => collected,
        None => return None,
    };

    match finalize_cached_analysis(
        suite,
        discovered,
        cache,
        moved_evals,
        texts,
        &opts.rule_filter,
        Vec::new(),
    ) {
        Ok((files, diagnostics, suppressed)) => Some(FixAndAnalyzeResult {
            summary,
            files,
            diagnostics,
            suppressed,
        }),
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

fn run_files_parallel(ctx: &FixFileCtx<'_>, discovered: &[DiscoveredFile]) -> Vec<(usize, FileWorkOutcome)> {
    let workers = default_worker_count(discovered.len());

    if workers <= 1 || discovered.len() <= 1 {
        return (0..discovered.len())
            .map(|idx| (idx, process_discovered_file(ctx, idx, &discovered[idx])))
            .collect();
    }

    let next_index = AtomicUsize::new(0);
    let mut results = thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| scope.spawn(|| run_worker(ctx, discovered, &next_index)))
            .collect();

        let mut merged = Vec::with_capacity(discovered.len());

        for handle in handles {
            merged.extend(handle.join().expect("fix worker panicked"));
        }

        merged
    });
    results.sort_by_key(|(idx, _)| *idx);

    results
}

fn run_worker(
    ctx: &FixFileCtx<'_>,
    discovered: &[DiscoveredFile],
    next_index: &AtomicUsize,
) -> Vec<(usize, FileWorkOutcome)> {
    let mut local = Vec::new();

    loop {
        let idx = next_index.fetch_add(1, Ordering::Relaxed);

        if idx >= discovered.len() {
            return local;
        }

        local.push((idx, process_discovered_file(ctx, idx, &discovered[idx])));
    }
}

fn collect_outcomes(
    outcomes: Vec<(usize, FileWorkOutcome)>,
    interner: &rspot_core::Interner,
    io: &mut CommandIo<'_>,
) -> Option<(FixSummary, Vec<MovedEval>)> {
    let mut summary = FixSummary::default();
    let mut moved_evals = Vec::new();

    for (_, outcome) in outcomes {
        match outcome {
            FileWorkOutcome::Done {
                evals,
                applied,
                wrote,
                conflicts,
                warning,
            } => {
                if let Some(message) = warning {
                    io.write_error(&message);
                }

                summary.conflicts += conflicts;

                if wrote {
                    summary.fixed_edits += applied;
                    summary.fixed_files += 1;
                }

                moved_evals.extend(evals);
            }
            FileWorkOutcome::Io(message) => {
                io.write_error(&message);

                return None;
            }
            FileWorkOutcome::Eval { table, errors } => {
                write_eval_errors(&errors, &table, interner, io);

                return None;
            }
        }
    }

    Some((summary, moved_evals))
}

fn process_discovered_file(ctx: &FixFileCtx<'_>, idx: usize, item: &DiscoveredFile) -> FileWorkOutcome {
    let source_id = SourceId(u32::try_from(idx).expect("source table exceeds u32::MAX"));
    let matched: Vec<(CacheOptions, &SourcePlan)> = ctx
        .suite
        .plans
        .iter()
        .enumerate()
        .filter(|(_, plan)| plan.matches_path(&item.relative))
        .map(|(plan_index, plan)| {
            let options = CacheOptions {
                plan_index,
                need_facts: ctx.has_cross_source || !plan.unique_rules.is_empty(),
                symbol_count: ctx.suite.interner.len(),
            };
            (options, plan)
        })
        .collect();

    if matched.is_empty() {
        return FileWorkOutcome::Done {
            evals: Vec::new(),
            applied: 0,
            wrote: false,
            conflicts: 0,
            warning: None,
        };
    }

    // Fast path: if every matching plan hits the cache and reports zero fixable diagnostics, skip disk I/O entirely.
    if let Some(cached_evals) = try_skip_clean_cached(ctx, idx, source_id, item, &matched) {
        return FileWorkOutcome::Done {
            evals: cached_evals,
            applied: 0,
            wrote: false,
            conflicts: 0,
            warning: None,
        };
    }

    let (original, meta) = match read_file_with_meta(&item.path) {
        Ok(loaded) => loaded,
        Err(err) => return FileWorkOutcome::Io(format!("Cannot read '{}': {err}.", item.path.display())),
    };

    let has_fix_rules = matched.iter().any(|(_, plan)| plan.rules.iter().any(|r| r.fix.is_some()));

    if !has_fix_rules {
        return evaluate_unchanged_file(ctx, idx, source_id, item, &matched, original, meta);
    }

    run_fix_and_keep_evals(ctx, idx, source_id, item, &matched, original, meta)
}

fn try_skip_clean_cached(
    ctx: &FixFileCtx<'_>,
    idx: usize,
    source_id: SourceId,
    item: &DiscoveredFile,
    matched: &[(CacheOptions, &SourcePlan)],
) -> Option<Vec<MovedEval>> {
    let cache = ctx.cache?;
    let mut cached = Vec::with_capacity(matched.len());

    for &(options, _) in matched {
        let eval = cache.try_take_fast(source_id, &item.relative, item.meta, options)?;

        if eval.diagnostics.iter().any(|diag| diag.fix.is_some()) {
            return None;
        }

        cached.push((idx, options, eval));
    }

    Some(cached)
}

fn evaluate_unchanged_file(
    ctx: &FixFileCtx<'_>,
    idx: usize,
    source_id: SourceId,
    item: &DiscoveredFile,
    matched: &[(CacheOptions, &SourcePlan)],
    original: String,
    meta: FileMeta,
) -> FileWorkOutcome {
    let mut single = SourceTable::new();
    let local_id = single.add(item.relative.clone(), original.clone());
    let file = single.get(local_id);
    let mut evals = Vec::with_capacity(matched.len());
    let mut errors = Vec::new();

    for &(options, plan) in matched {
        let run = || evaluate_source_with_facts(plan, file, options.need_facts);
        let result = ctx
            .cache
            .map_or_else(run, |cache| cache.evaluate_with_text(file, meta, options, run));

        match result {
            Ok(eval) => evals.push((idx, options, remap_source_id(eval, source_id))),
            Err(found) => errors.extend(found),
        }
    }

    if !errors.is_empty() {
        return FileWorkOutcome::Eval { table: single, errors };
    }

    *ctx.texts[idx].lock().expect("text slot lock poisoned") = Some(original);
    FileWorkOutcome::Done {
        evals,
        applied: 0,
        wrote: false,
        conflicts: 0,
        warning: None,
    }
}

enum LoopOutcome {
    Converged {
        content: String,
        evals: Vec<(CacheOptions, SourceEval)>,
        applied: usize,
        conflicts: usize,
    },
    Cycle {
        rules: Vec<Symbol>,
        evals: Vec<(CacheOptions, SourceEval)>,
    },
    MaxPasses {
        remaining: usize,
        evals: Vec<(CacheOptions, SourceEval)>,
    },
}

fn run_fix_and_keep_evals(
    ctx: &FixFileCtx<'_>,
    idx: usize,
    source_id: SourceId,
    item: &DiscoveredFile,
    matched: &[(CacheOptions, &SourcePlan)],
    original: String,
    orig_meta: FileMeta,
) -> FileWorkOutcome {
    let outcome = match run_file_fix_loop(ctx, &item.relative, matched, &original) {
        Ok(outcome) => outcome,
        Err((table, errors)) => return FileWorkOutcome::Eval { table, errors },
    };

    match outcome {
        LoopOutcome::Converged {
            content,
            evals,
            applied,
            conflicts,
        } => {
            let changed = content != original;
            let meta = if changed {
                if let Err(err) = fs::write(&item.path, &content) {
                    return FileWorkOutcome::Io(format!("Cannot write '{}': {err}.", item.path.display()));
                }

                fresh_file_meta(&item.path, content.len() as u64)
            } else {
                orig_meta
            };

            let moved = stage_evals(ctx, idx, source_id, &item.relative, &content, meta, evals);
            *ctx.texts[idx].lock().expect("text slot lock poisoned") = Some(content);
            FileWorkOutcome::Done {
                evals: moved,
                applied,
                wrote: changed,
                conflicts,
                warning: None,
            }
        }
        LoopOutcome::Cycle { rules, evals } => {
            let names: Vec<&str> = rules.into_iter().map(|id| ctx.suite.interner.resolve(id)).collect();
            let warning = format!(
                "Skipped fixes in '{}': cycle detected involving {}.",
                item.relative,
                names.join(", ")
            );

            let moved = stage_evals(ctx, idx, source_id, &item.relative, &original, orig_meta, evals);
            *ctx.texts[idx].lock().expect("text slot lock poisoned") = Some(original);
            FileWorkOutcome::Done {
                evals: moved,
                applied: 0,
                wrote: false,
                conflicts: 0,
                warning: Some(warning),
            }
        }
        LoopOutcome::MaxPasses { remaining, evals } => {
            let warning = format!(
                "Skipped fixes in '{}': reached max fix passes with {remaining} pending edit(s).",
                item.relative
            );

            let moved = stage_evals(ctx, idx, source_id, &item.relative, &original, orig_meta, evals);
            *ctx.texts[idx].lock().expect("text slot lock poisoned") = Some(original);
            FileWorkOutcome::Done {
                evals: moved,
                applied: 0,
                wrote: false,
                conflicts: 0,
                warning: Some(warning),
            }
        }
    }
}

fn stage_evals(
    ctx: &FixFileCtx<'_>,
    idx: usize,
    source_id: SourceId,
    relative_path: &str,
    content: &str,
    meta: FileMeta,
    evals: Vec<(CacheOptions, SourceEval)>,
) -> Vec<MovedEval> {
    let Some(cache) = ctx.cache else {
        return evals
            .into_iter()
            .map(|(options, eval)| (idx, options, remap_source_id(eval, source_id)))
            .collect();
    };

    let mut single = SourceTable::new();
    let local_id = single.add(relative_path.to_string(), content);
    let file = single.get(local_id);

    evals
        .into_iter()
        .map(|(options, eval)| {
            let stored = cache
                .evaluate_with_text(file, meta, options, || Ok(eval))
                .expect("precomputed eval cannot fail");
            (idx, options, remap_source_id(stored, source_id))
        })
        .collect()
}

fn fresh_file_meta(path: &std::path::Path, len: u64) -> FileMeta {
    fs::metadata(path).map_or(FileMeta { len, mtime: None }, |meta| FileMeta::from_metadata(&meta))
}

fn run_file_fix_loop(
    ctx: &FixFileCtx<'_>,
    relative_path: &str,
    matched: &[(CacheOptions, &SourcePlan)],
    original: &str,
) -> Result<LoopOutcome, (SourceTable, Vec<EvalError>)> {
    let mut current = original.to_string();
    let mut seen = HashSet::from([hash_text(&current)]);
    let mut rules = BTreeSet::new();
    let mut applied = 0usize;
    let mut conflicts = 0usize;
    let mut initial_evals: Option<Vec<(CacheOptions, SourceEval)>> = None;

    for pass in 1..=MAX_FIX_PASSES {
        let (evals, candidates) = evaluate_pass(ctx, relative_path, matched, &current)?;

        if candidates.is_empty() {
            return Ok(LoopOutcome::Converged {
                content: current,
                evals,
                applied,
                conflicts,
            });
        }

        if pass == 1 {
            initial_evals = Some(evals);
        }

        let edits: Vec<TextEdit> = candidates.iter().map(|(_, edit)| edit.clone()).collect();

        for (rule_id, _) in &candidates {
            rules.insert(*rule_id);
        }

        let step = apply_edits(&current, &edits);

        if !seen.insert(hash_text(&step.content)) {
            return Ok(LoopOutcome::Cycle {
                rules: rules.into_iter().collect(),
                evals: initial_evals.unwrap_or_default(),
            });
        }

        current = step.content;
        applied += step.applied;
        conflicts = step.conflicts;
    }

    let (evals, candidates) = evaluate_pass(ctx, relative_path, matched, &current)?;

    if candidates.is_empty() {
        Ok(LoopOutcome::Converged {
            content: current,
            evals,
            applied,
            conflicts,
        })
    } else {
        Ok(LoopOutcome::MaxPasses {
            remaining: candidates.len(),
            evals: initial_evals.unwrap_or_default(),
        })
    }
}

fn evaluate_pass(
    ctx: &FixFileCtx<'_>,
    relative_path: &str,
    matched: &[(CacheOptions, &SourcePlan)],
    text: &str,
) -> Result<(Vec<(CacheOptions, SourceEval)>, Vec<(Symbol, TextEdit)>), (SourceTable, Vec<EvalError>)> {
    let mut table = SourceTable::new();
    let id = table.add(relative_path, text);
    let file = table.get(id);
    let mut evals = Vec::with_capacity(matched.len());
    let mut errors = Vec::new();

    for &(options, plan) in matched {
        match evaluate_source_with_facts(plan, file, options.need_facts) {
            Ok(eval) => evals.push((options, eval)),
            Err(found) => errors.extend(found),
        }
    }

    if !errors.is_empty() {
        return Err((table, errors));
    }

    let mut diagnostics: Vec<Diagnostic> = evals
        .iter()
        .flat_map(|(_, eval)| eval.diagnostics.iter().cloned())
        .collect();

    filter_candidates(ctx, &mut diagnostics, &table);

    let candidates = diagnostics
        .into_iter()
        .filter_map(|diag| {
            let edit = diag.fix?;

            if edit.replacement == edit.span.slice(text) {
                return None;
            }

            Some((diag.rule_id, edit))
        })
        .collect();

    Ok((evals, candidates))
}

fn filter_candidates(ctx: &FixFileCtx<'_>, diagnostics: &mut Vec<Diagnostic>, table: &SourceTable) {
    ctx.rule_filter.filter_diagnostics(diagnostics, ctx.suite);
    let _ = filter_suppressed_diagnostics(diagnostics, &ctx.suite.plans, table, &ctx.suite.interner);

    if let Some(baseline) = ctx.baseline {
        let _ = baseline.filter_diagnostics(diagnostics, table, &ctx.suite.interner);
    }
}

fn hash_text(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();

    text.hash(&mut hasher);

    hasher.finish()
}
