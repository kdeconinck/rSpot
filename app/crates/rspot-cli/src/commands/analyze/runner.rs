// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Parallel, cached, and cross-source rule execution for `rspot analyze`.
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use rspot_core::{
    Diagnostic, EvalError, FactInstance, Interner, SourceEval, SourceFile, SourceId, SourcePlan, SourceTable,
    SuppressedDiagnostic, collect_expr_fact_refs, evaluate_cross_plan_with_liveness, evaluate_deferred_fact_rules,
    evaluate_groups, evaluate_joins, evaluate_queries, evaluate_require_any, evaluate_source_with_facts,
    evaluate_unique, filter_suppressed_diagnostics_detailed,
};

use super::discovery::{DiscoveredFile, read_file_with_meta};
use crate::cache::{AnalysisCache, CacheOptions, FileMeta};
use crate::definition::CompiledSuite;
use crate::filter::RuleFilter;

/// Minimum matching files before spawning worker threads for a source plan.
const MIN_PARALLEL_FILES: usize = 16;

pub(super) enum RunFailure {
    Io(String),
    Eval { files: SourceTable, errors: Vec<EvalError> },
}

pub(super) fn default_worker_count(file_count: usize) -> usize {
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
pub(super) fn run_suite_with_workers(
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

    collect_plan_live_facts(suite, &mut live);
    collect_join_live_facts(suite, &mut live);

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

fn collect_plan_live_facts(suite: &CompiledSuite, live: &mut HashSet<(String, String)>) {
    for plan in &suite.plans {
        let source = suite.interner.resolve(plan.name);

        for rule in &plan.unique_rules {
            live.insert((source.to_string(), rule.fact_name.clone()));
        }

        for rule in plan.fact_rules.iter().filter(|rule| rule.deferred) {
            live.insert((source.to_string(), rule.fact_name.clone()));

            if let Some(filter) = &rule.filter {
                collect_expr_fact_refs(filter, live);
            }
        }
    }
}

fn collect_join_live_facts(suite: &CompiledSuite, live: &mut HashSet<(String, String)>) {
    for rule in &suite.joins {
        live.insert((rule.left_source.clone(), rule.left_fact.clone()));
        live.insert((rule.right_source.clone(), rule.right_fact.clone()));
        collect_exemption_live_facts(&rule.exemptions, live);
    }
}

fn collect_exemption_live_facts(exemptions: &[rspot_core::JoinExemption], live: &mut HashSet<(String, String)>) {
    for exemption in exemptions {
        match exemption {
            rspot_core::JoinExemption::Condition(expr) => collect_expr_fact_refs(expr, live),
            rspot_core::JoinExemption::Related { source, fact, .. } => {
                live.insert((source.clone(), fact.clone()));
            }
        }
    }
}

fn extend_eval_result(
    result: Result<Vec<Diagnostic>, Vec<EvalError>>,
    diagnostics: &mut Vec<Diagnostic>,
    errors: &mut Vec<EvalError>,
) {
    match result {
        Ok(found) => diagnostics.extend(found),
        Err(found) => errors.extend(found),
    }
}

fn evaluate_deferred_unique(
    suite: &CompiledSuite,
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
    diagnostics: &mut Vec<Diagnostic>,
    errors: &mut Vec<EvalError>,
) {
    for plan in suite.plans.iter().filter(|plan| !plan.unique_rules.is_empty()) {
        let source_name = suite.interner.resolve(plan.name);
        let Some(plan_facts) = facts_by_source.get(source_name) else {
            continue;
        };

        extend_eval_result(evaluate_unique(plan, plan_facts), diagnostics, errors);
    }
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
        evaluate_deferred_unique(suite, facts_by_source, diagnostics, errors);
    }

    if flags.has_deferred_rules {
        extend_eval_result(
            evaluate_deferred_fact_rules(&suite.plans, &suite.interner, facts_by_source),
            diagnostics,
            errors,
        );
    }

    if flags.has_joins {
        extend_eval_result(evaluate_joins(&suite.joins, facts_by_source), diagnostics, errors);
    }

    if flags.has_groups {
        extend_eval_result(evaluate_groups(&suite.groups, facts_by_source), diagnostics, errors);
    }

    if flags.has_queries {
        extend_eval_result(evaluate_queries(&suite.queries, facts_by_source), diagnostics, errors);
    }

    if flags.has_require_any {
        diagnostics.extend(evaluate_require_any(&suite.require_any, facts_by_source));
    }
}

pub(super) type MovedEval = (usize, CacheOptions, SourceEval);

pub(super) fn need_facts_for_suite(suite: &CompiledSuite) -> bool {
    CrossFlags::from_suite(suite).has_cross_source()
}

pub(super) fn finalize_cached_analysis(
    suite: &CompiledSuite,
    discovered: &[DiscoveredFile],
    cache: Option<&AnalysisCache>,
    moved_evals: Vec<MovedEval>,
    texts: Vec<Mutex<Option<String>>>,
    rule_filter: &RuleFilter,
    mut errors: Vec<EvalError>,
) -> Result<(SourceTable, Vec<Diagnostic>, Vec<SuppressedDiagnostic>), RunFailure> {
    let mut diagnostics = Vec::new();
    let flags = CrossFlags::from_suite(suite);

    if let Some(cache) = cache {
        flush_cached_evals(cache, discovered, &moved_evals);
    }

    let mut facts_by_source = finalize_cached_facts(suite, &flags, moved_evals, &mut diagnostics, &mut errors);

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

pub(super) fn run_suite_cached(
    suite: &CompiledSuite,
    discovered: &[DiscoveredFile],
    cache: &AnalysisCache,
    rule_filter: &RuleFilter,
) -> Result<(SourceTable, Vec<Diagnostic>, Vec<SuppressedDiagnostic>), RunFailure> {
    let mut errors = Vec::new();
    let has_cross_source = CrossFlags::from_suite(suite).has_cross_source();
    let texts: Vec<Mutex<Option<String>>> = (0..discovered.len()).map(|_| Mutex::new(None)).collect();
    let moved_evals = evaluate_all_plans_cached(suite, discovered, cache, &texts, has_cross_source, &mut errors)?;

    finalize_cached_analysis(suite, discovered, Some(cache), moved_evals, texts, rule_filter, errors)
}

fn evaluate_all_plans_cached(
    suite: &CompiledSuite,
    discovered: &[DiscoveredFile],
    cache: &AnalysisCache,
    texts: &[Mutex<Option<String>>],
    has_cross_source: bool,
    errors: &mut Vec<EvalError>,
) -> Result<Vec<MovedEval>, RunFailure> {
    let mut moved_evals = Vec::new();

    for (plan_index, plan) in suite.plans.iter().enumerate() {
        let need_facts = has_cross_source || !plan.unique_rules.is_empty();
        let matching: Vec<usize> = discovered
            .iter()
            .enumerate()
            .filter_map(|(idx, file)| plan.matches_path(&file.relative).then_some(idx))
            .collect();

        let options = CacheOptions {
            plan_index,
            need_facts,
            symbol_count: suite.interner.len(),
        };

        let evaluation = CachedFileEvaluation {
            plan,
            cache,
            discovered,
            texts,
            options,
        };

        let outcomes = evaluate_cached_plan_files(evaluation, &matching, default_worker_count(matching.len()));

        for (idx, outcome) in matching.into_iter().zip(outcomes) {
            match outcome {
                Ok(eval) => moved_evals.push((idx, options, eval)),
                Err(CachedOutcomeErr::Io(message)) => return Err(RunFailure::Io(message)),
                Err(CachedOutcomeErr::Eval(found)) => errors.extend(found),
            }
        }
    }

    Ok(moved_evals)
}

fn flush_cached_evals(cache: &AnalysisCache, discovered: &[DiscoveredFile], moved_evals: &[MovedEval]) {
    let live_paths: HashSet<&str> = discovered.iter().map(|item| item.relative.as_str()).collect();

    if !cache.needs_flush(Some(&live_paths)) {
        return;
    }

    let moved_refs: Vec<(&str, CacheOptions, &SourceEval)> = moved_evals
        .iter()
        .map(|(idx, opts, eval)| (discovered[*idx].relative.as_str(), *opts, eval))
        .collect();

    cache.flush_with_evals(Some(&live_paths), &moved_refs);
}

fn finalize_cached_facts(
    suite: &CompiledSuite,
    flags: &CrossFlags,
    moved_evals: Vec<MovedEval>,
    diagnostics: &mut Vec<Diagnostic>,
    errors: &mut Vec<EvalError>,
) -> BTreeMap<String, Vec<FactInstance>> {
    let has_cross_source = flags.has_cross_source();
    let mut by_plan: Vec<Vec<FactInstance>> = (0..suite.plans.len()).map(|_| Vec::new()).collect();

    for (_, opts, eval) in moved_evals {
        diagnostics.extend(eval.diagnostics);
        by_plan[opts.plan_index].extend(eval.facts);
    }

    let mut facts_by_source = BTreeMap::new();

    for (plan_index, plan_facts) in by_plan.into_iter().enumerate() {
        let plan = &suite.plans[plan_index];

        if !flags.has_cross_computed && !plan.unique_rules.is_empty() {
            extend_eval_result(evaluate_unique(plan, &plan_facts), diagnostics, errors);
        }

        if has_cross_source {
            let source_name = suite.interner.resolve(plan.name).to_string();

            facts_by_source.insert(source_name, plan_facts);
        }
    }

    facts_by_source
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

pub(super) fn run_suite_detailed(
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
    let mut plan_ctx = PlanEvalCtx {
        suite,
        sources,
        worker_override,
        cache,
        flags: &flags,
        diagnostics: &mut diagnostics,
        errors: &mut errors,
    };

    for (plan_index, plan) in suite.plans.iter().enumerate() {
        let plan_facts = evaluate_plan_detailed(&mut plan_ctx, plan_index, plan);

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

struct PlanEvalCtx<'a> {
    suite: &'a CompiledSuite,
    sources: &'a SourceTable,
    worker_override: Option<usize>,
    cache: Option<&'a AnalysisCache>,
    flags: &'a CrossFlags,
    diagnostics: &'a mut Vec<Diagnostic>,
    errors: &'a mut Vec<EvalError>,
}

fn evaluate_plan_detailed(ctx: &mut PlanEvalCtx<'_>, plan_index: usize, plan: &SourcePlan) -> Vec<FactInstance> {
    let need_facts = ctx.flags.has_cross_source() || !plan.unique_rules.is_empty();
    let matching: Vec<&SourceFile> = ctx
        .sources
        .iter()
        .filter(|file| plan.matches_path(file.path()))
        .collect();

    let workers = ctx
        .worker_override
        .map(|count| count.clamp(1, matching.len().max(1)))
        .unwrap_or_else(|| default_worker_count(matching.len()));

    let evaluation = FileEvaluation {
        plan,
        cache: ctx.cache,
        options: CacheOptions {
            plan_index,
            need_facts,
            symbol_count: ctx.suite.interner.len(),
        },
    };

    let mut plan_facts = Vec::new();

    for outcome in evaluate_plan_files(evaluation, &matching, workers) {
        match outcome {
            Ok(eval) => {
                ctx.diagnostics.extend(eval.diagnostics);
                plan_facts.extend(eval.facts);
            }
            Err(found) => ctx.errors.extend(found),
        }
    }

    if !ctx.flags.has_cross_computed && !plan.unique_rules.is_empty() {
        extend_eval_result(evaluate_unique(plan, &plan_facts), ctx.diagnostics, ctx.errors);
    }

    plan_facts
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

pub(super) fn remap_source_id(mut eval: SourceEval, target: SourceId) -> SourceEval {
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
    let mut indexed = thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| scope.spawn(|| run_cached_worker(&evaluation, indices, &next_index)))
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

fn run_cached_worker(
    evaluation: &CachedFileEvaluation<'_>,
    indices: &[usize],
    next_index: &AtomicUsize,
) -> Vec<(usize, Result<SourceEval, CachedOutcomeErr>)> {
    let mut local = Vec::new();

    loop {
        let pos = next_index.fetch_add(1, Ordering::Relaxed);

        if pos >= indices.len() {
            return local;
        }

        local.push((pos, evaluation.evaluate(indices[pos])));
    }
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

        let eval = || evaluate_source_with_facts(self.plan, file, self.options.need_facts);

        self.cache
            .map_or_else(eval, |cache| cache.evaluate_with_text(file, meta, self.options, eval))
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
    let mut indexed = thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| scope.spawn(|| run_plan_worker(&evaluation, files, &next_index)))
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

fn run_plan_worker(
    evaluation: &FileEvaluation<'_>,
    files: &[&SourceFile],
    next_index: &AtomicUsize,
) -> Vec<(usize, Result<SourceEval, Vec<EvalError>>)> {
    let mut local = Vec::new();

    loop {
        let idx = next_index.fetch_add(1, Ordering::Relaxed);

        if idx >= files.len() {
            return local;
        }

        local.push((idx, evaluation.evaluate(files[idx])));
    }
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
