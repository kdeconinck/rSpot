// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Applies rule autofixes to matching files with cross-plan cycle detection and pass limits.
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

use rspot_cmd::CommandIo;
use rspot_core::{
    Diagnostic, EvalError, SourcePlan, SourceTable, Symbol, TextEdit, apply_edits, evaluate_source,
    filter_suppressed_diagnostics,
};

use super::discovery::{DiscoveredFile, discover_sources};
use super::{AnalyzeOptions, write_eval_errors};
use crate::baseline::Baseline;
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

/// Applies safe autofixes for all matching files in `target_dir`, returning `None` on I/O or eval error.
pub(super) fn apply_suite_fixes(
    suite: &CompiledSuite,
    target_dir: &Path,
    opts: &AnalyzeOptions<'_>,
    io: &mut CommandIo<'_>,
) -> Option<FixSummary> {
    let discovered = match discover_sources(suite, target_dir) {
        Ok(items) => items,
        Err(message) => {
            io.write_error(&message);

            return None;
        }
    };

    let mut summary = FixSummary::default();
    let ctx = FixFileCtx {
        suite,
        rule_filter: &opts.rule_filter,
        baseline: opts.baseline.as_ref(),
    };

    for item in &discovered {
        let plans: Vec<&SourcePlan> = suite
            .plans
            .iter()
            .filter(|plan| plan.matches_path(&item.relative))
            .collect();

        if !plans
            .iter()
            .any(|plan| plan.rules.iter().any(|rule| rule.fix.is_some()))
        {
            continue;
        }

        if !process_file(&ctx, item, &plans, &mut summary, io) {
            return None;
        }
    }

    Some(summary)
}

struct FixFileCtx<'a> {
    suite: &'a CompiledSuite,
    rule_filter: &'a RuleFilter,
    baseline: Option<&'a Baseline>,
}

fn process_file(
    ctx: &FixFileCtx<'_>,
    item: &DiscoveredFile,
    plans: &[&SourcePlan],
    summary: &mut FixSummary,
    io: &mut CommandIo<'_>,
) -> bool {
    let original = match fs::read_to_string(&item.path) {
        Ok(text) => text,
        Err(err) => {
            io.write_error(&format!("Cannot read '{}': {err}.", item.path.display()));

            return false;
        }
    };

    let outcome = match run_file_fix_loop(ctx, &item.relative, plans, &original) {
        Ok(outcome) => outcome,
        Err((table, errors)) => {
            write_eval_errors(&errors, &table, &ctx.suite.interner, io);

            return false;
        }
    };

    record_file_outcome(ctx.suite, item, &original, outcome, summary, io)
}

enum FileFixOutcome {
    Converged {
        content: String,
        applied: usize,
        conflicts: usize,
    },
    Cycle {
        rules: Vec<Symbol>,
    },
    MaxPasses {
        remaining: usize,
    },
}

fn run_file_fix_loop(
    ctx: &FixFileCtx<'_>,
    relative_path: &str,
    plans: &[&SourcePlan],
    original: &str,
) -> Result<FileFixOutcome, (SourceTable, Vec<EvalError>)> {
    let mut current = original.to_string();
    let mut seen = HashSet::from([hash_text(&current)]);
    let mut rules = BTreeSet::new();
    let mut applied = 0usize;
    let mut conflicts = 0usize;

    for _ in 1..=MAX_FIX_PASSES {
        let candidates = collect_file_candidates(ctx, relative_path, plans, &current)?;

        if candidates.is_empty() {
            return Ok(FileFixOutcome::Converged {
                content: current,
                applied,
                conflicts,
            });
        }

        let edits: Vec<TextEdit> = candidates.iter().map(|(_, edit)| edit.clone()).collect();

        for (rule_id, _) in &candidates {
            rules.insert(*rule_id);
        }

        let pass = apply_edits(&current, &edits);
        let next_hash = hash_text(&pass.content);

        if !seen.insert(next_hash) {
            return Ok(FileFixOutcome::Cycle {
                rules: rules.into_iter().collect(),
            });
        }

        current = pass.content;
        applied += pass.applied;
        conflicts = pass.conflicts;
    }

    let remaining = collect_file_candidates(ctx, relative_path, plans, &current)?.len();

    if remaining == 0 {
        Ok(FileFixOutcome::Converged {
            content: current,
            applied,
            conflicts,
        })
    } else {
        Ok(FileFixOutcome::MaxPasses { remaining })
    }
}

fn collect_file_candidates(
    ctx: &FixFileCtx<'_>,
    relative_path: &str,
    plans: &[&SourcePlan],
    text: &str,
) -> Result<Vec<(Symbol, TextEdit)>, (SourceTable, Vec<EvalError>)> {
    let mut table = SourceTable::new();
    let id = table.add(relative_path, text);
    let file = table.get(id);
    let mut diagnostics = Vec::new();
    let mut errors = Vec::new();

    for plan in plans {
        match evaluate_source(plan, file) {
            Ok(found) => diagnostics.extend(found),
            Err(found) => errors.extend(found),
        }
    }

    if !errors.is_empty() {
        return Err((table, errors));
    }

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

    Ok(candidates)
}

fn filter_candidates(ctx: &FixFileCtx<'_>, diagnostics: &mut Vec<Diagnostic>, table: &SourceTable) {
    ctx.rule_filter.filter_diagnostics(diagnostics, ctx.suite);
    let _ = filter_suppressed_diagnostics(diagnostics, &ctx.suite.plans, table, &ctx.suite.interner);

    if let Some(baseline) = ctx.baseline {
        let _ = baseline.filter_diagnostics(diagnostics, table, &ctx.suite.interner);
    }
}

fn record_file_outcome(
    suite: &CompiledSuite,
    item: &DiscoveredFile,
    original: &str,
    outcome: FileFixOutcome,
    summary: &mut FixSummary,
    io: &mut CommandIo<'_>,
) -> bool {
    match outcome {
        FileFixOutcome::Converged {
            content,
            applied,
            conflicts,
        } => {
            summary.conflicts += conflicts;

            if content == original {
                return true;
            }

            if let Err(err) = fs::write(&item.path, &content) {
                io.write_error(&format!("Cannot write '{}': {err}.", item.path.display()));

                return false;
            }

            summary.fixed_edits += applied;
            summary.fixed_files += 1;

            true
        }
        FileFixOutcome::Cycle { rules } => {
            let names: Vec<&str> = rules.into_iter().map(|id| suite.interner.resolve(id)).collect();

            io.write_error(&format!(
                "Skipped fixes in '{}': cycle detected involving {}.",
                item.relative,
                names.join(", ")
            ));

            true
        }
        FileFixOutcome::MaxPasses { remaining } => {
            io.write_error(&format!(
                "Skipped fixes in '{}': reached max fix passes with {remaining} pending edit(s).",
                item.relative
            ));

            true
        }
    }
}

fn hash_text(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();

    text.hash(&mut hasher);

    hasher.finish()
}
