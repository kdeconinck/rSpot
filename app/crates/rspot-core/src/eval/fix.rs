// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Non-overlapping single-pass edit application and cycle-safe fixed-point autofix runner.
use std::collections::{BTreeSet, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use super::{EvalError, evaluate_source, filter_suppressed_diagnostics};
use crate::{Diagnostic, Interner, SourcePlan, SourceTable, Symbol, TextEdit};

/// Result of applying a single pass of candidate [`TextEdit`]s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditPassResult {
    /// Updated source text after applying all non-overlapping edits.
    pub content: String,

    /// Number of edits applied during this pass.
    pub applied: usize,

    /// Number of candidate edits skipped because they overlapped an earlier edit.
    pub conflicts: usize,
}

/// Applies non-overlapping `edits` to `source` in a single pass.
///
/// Edits are sorted by `(span.start, span.end)` (preserving input order for identical spans).
/// Edits overlapping an already-accepted edit are skipped and counted in `conflicts`.
pub fn apply_edits(source: &str, edits: &[TextEdit]) -> EditPassResult {
    let mut ordered: Vec<&TextEdit> = edits.iter().collect();

    ordered.sort_by_key(|edit| (edit.span.start, edit.span.end));

    let (accepted, conflicts) = select_non_overlapping(&ordered);
    let content = splice_edits(source, &accepted);

    EditPassResult {
        content,
        applied: accepted.len(),
        conflicts,
    }
}

fn select_non_overlapping<'a>(ordered: &[&'a TextEdit]) -> (Vec<&'a TextEdit>, usize) {
    let mut accepted: Vec<&'a TextEdit> = Vec::with_capacity(ordered.len());
    let mut conflicts = 0usize;

    for edit in ordered {
        if let Some(prev) = accepted.last()
            && edits_overlap(prev, edit)
        {
            conflicts += 1;

            continue;
        }

        accepted.push(edit);
    }

    (accepted, conflicts)
}

/// Assumes `(first.span.start, first.span.end) <= (second.span.start, second.span.end)`.
fn edits_overlap(first: &TextEdit, second: &TextEdit) -> bool {
    if first.span == second.span {
        return true;
    }

    second.span.start < first.span.end
}

fn splice_edits(source: &str, accepted: &[&TextEdit]) -> String {
    let mut output = String::with_capacity(source.len());
    let mut cursor = 0usize;

    for edit in accepted {
        let start = edit.span.start as usize;
        let end = edit.span.end as usize;

        output.push_str(&source[cursor..start]);
        output.push_str(&edit.replacement);
        cursor = end;
    }

    output.push_str(&source[cursor..]);

    output
}

/// Configuration for fixed-point autofix application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixOptions {
    /// Maximum number of evaluation-and-edit passes before stopping.
    pub max_passes: usize,

    /// When `true`, skip diagnostics suppressed by inline `spot:ignore` directives.
    pub respect_suppressions: bool,
}

impl Default for FixOptions {
    fn default() -> Self {
        Self {
            max_passes: 10,
            respect_suppressions: true,
        }
    }
}

/// Termination state of [`apply_fixes_to_source`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FixStatus {
    /// No further non-trivial edits remained.
    Converged,

    /// File returned to a previously seen content hash; edits were rolled back.
    CycleDetected {
        /// Rule IDs that emitted applied edits during the loop.
        rules: Vec<Symbol>,
    },

    /// Hit `max_passes` while edits were still being produced.
    MaxPassesReached {
        /// Number of pending edits found on the final pass.
        remaining: usize,
    },
}

/// Outcome of running fixed-point autofix on a single source file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixOutcome {
    /// Final source text (equals original text if unchanged or reverted on a cycle).
    pub content: String,

    /// Whether `content` differs from the input text.
    pub changed: bool,

    /// Total number of individual edits applied across all passes.
    pub applied_count: usize,

    /// Number of evaluation passes executed.
    pub passes: usize,

    /// Number of edits skipped due to overlaps on the last pass that ran edits.
    pub conflicts: usize,

    /// Rule IDs that contributed applied edits.
    pub fixed_rules: Vec<Symbol>,

    /// How the fix loop terminated.
    pub status: FixStatus,
}

/// Runs autofix on a single file in memory until convergence, cycle detection, or `max_passes`.
pub fn apply_fixes_to_source(
    plan: &SourcePlan,
    path: &str,
    content: &str,
    interner: &Interner,
    options: FixOptions,
) -> Result<FixOutcome, Vec<EvalError>> {
    apply_fixes_to_source_with(plan, path, content, interner, options, |_| true)
}

/// Runs autofix on a single file, only applying fixes from diagnostics matching `allow`.
pub fn apply_fixes_to_source_with<F>(
    plan: &SourcePlan,
    path: &str,
    content: &str,
    interner: &Interner,
    options: FixOptions,
    mut allow: F,
) -> Result<FixOutcome, Vec<EvalError>>
where
    F: FnMut(&Diagnostic) -> bool,
{
    let mut state = FixLoopState::new(content);
    let max_passes = options.max_passes.max(1);

    for pass in 1..=max_passes {
        let candidates = collect_fix_candidates(plan, path, &state.current, interner, options, &mut allow)?;

        if candidates.is_empty() {
            return Ok(state.finish(pass, 0, FixStatus::Converged));
        }

        let Some(step) = state.apply_step(&candidates) else {
            return Ok(FixOutcome {
                content: content.to_string(),
                changed: false,
                applied_count: 0,
                passes: pass,
                conflicts: 0,
                fixed_rules: state.rules_vec(),
                status: FixStatus::CycleDetected {
                    rules: state.rules_vec(),
                },
            });
        };

        state.conflicts = step.conflicts;
    }

    let remaining = collect_fix_candidates(plan, path, &state.current, interner, options, &mut allow)?.len();
    let status = if remaining == 0 {
        FixStatus::Converged
    } else {
        FixStatus::MaxPassesReached { remaining }
    };

    let final_conflicts = state.conflicts;

    Ok(state.finish(max_passes, final_conflicts, status))
}

struct FixLoopState {
    original: String,
    current: String,
    seen: HashSet<u64>,
    applied_count: usize,
    conflicts: usize,
    rules: BTreeSet<Symbol>,
}

struct AppliedStep {
    conflicts: usize,
}

impl FixLoopState {
    fn new(content: &str) -> Self {
        let mut seen = HashSet::new();

        seen.insert(hash_text(content));
        Self {
            original: content.to_string(),
            current: content.to_string(),
            seen,
            applied_count: 0,
            conflicts: 0,
            rules: BTreeSet::new(),
        }
    }

    fn apply_step(&mut self, candidates: &[(Symbol, TextEdit)]) -> Option<AppliedStep> {
        let edits: Vec<TextEdit> = candidates.iter().map(|(_, edit)| edit.clone()).collect();
        let result = apply_edits(&self.current, &edits);
        let next_hash = hash_text(&result.content);

        for (rule_id, _) in candidates {
            self.rules.insert(*rule_id);
        }

        if !self.seen.insert(next_hash) {
            return None;
        }

        self.current = result.content;
        self.applied_count += result.applied;

        Some(AppliedStep {
            conflicts: result.conflicts,
        })
    }

    fn rules_vec(&self) -> Vec<Symbol> {
        self.rules.iter().copied().collect()
    }

    fn finish(self, passes: usize, conflicts: usize, status: FixStatus) -> FixOutcome {
        let changed = self.current != self.original;

        FixOutcome {
            content: self.current,
            changed,
            applied_count: self.applied_count,
            passes,
            conflicts,
            fixed_rules: self.rules.into_iter().collect(),
            status,
        }
    }
}

fn collect_fix_candidates<F>(
    plan: &SourcePlan,
    path: &str,
    text: &str,
    interner: &Interner,
    options: FixOptions,
    allow: &mut F,
) -> Result<Vec<(Symbol, TextEdit)>, Vec<EvalError>>
where
    F: FnMut(&Diagnostic) -> bool,
{
    let mut table = SourceTable::new();
    let id = table.add(path, text);
    let file = table.get(id);
    let mut diagnostics = evaluate_source(plan, file)?;

    if options.respect_suppressions && !plan.comments.is_empty() {
        let _ = filter_suppressed_diagnostics(&mut diagnostics, std::slice::from_ref(plan), &table, interner);
    }

    let candidates = diagnostics
        .into_iter()
        .filter(|diag| allow(diag))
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

fn hash_text(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();

    text.hash(&mut hasher);

    hasher.finish()
}
