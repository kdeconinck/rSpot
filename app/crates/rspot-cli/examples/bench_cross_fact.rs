// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Breaks down `cross-fact-suite` post-extraction evaluation step by step.
use std::collections::BTreeMap;
use std::env;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use rspot_core::{
    CrossEvalPlan, CrossEvalStep, DefineEnv, DerivedRule, FactInstance, FileSetEnv, GroupRule, Interner, QueryRule,
    RequireAnyRule, SourcePlan, SourceTable, evaluate_cross_plan, evaluate_groups, evaluate_queries,
    evaluate_require_any, evaluate_source_with_facts, lower_cross_fact_plan_located,
    lower_derived_rules_located_with_defines, lower_group_rules_with_defines, lower_query_rules_with_defines,
    lower_require_any_rules, lower_source_with_defines, parse_definition_file,
};

use rspot_output::{Column, Table};

const DEFAULT_FILES: usize = 3000;
const DEFAULT_RUNS: usize = 5;
const WARMUP_RUNS: usize = 1;

struct Config {
    files: usize,
    runs: usize,
}

struct CompiledCross {
    plans: Vec<SourcePlan>,
    derives: Vec<DerivedRule>,
    cross_plan: CrossEvalPlan,
    groups: Vec<GroupRule>,
    queries: Vec<QueryRule>,
    require_any: Vec<RequireAnyRule>,
    interner: Interner,
}

struct Row {
    label: String,
    kind: &'static str,
    median: Duration,
}

fn main() -> Result<(), String> {
    let config = parse_args(env::args().skip(1))?;
    let suite = compile_cross_suite()?;
    let (sources, total_bytes) = build_cross_sources(config.files);
    let base_facts = extract_all_facts(&suite, &sources)?;
    let fact_count: usize = base_facts.values().map(Vec::len).sum();

    let (rows, total_cross) = measure_breakdown(&suite, &base_facts, config.runs)?;

    println!(
        "rSpot cross-fact-suite Cross Breakdown (files: {}, {:.1} KiB, base facts: {fact_count}, \
         warmup: {WARMUP_RUNS}, runs: {})",
        config.files,
        total_bytes as f64 / 1024.0,
        config.runs
    );

    println!();
    println!("{}", render_table(&rows, total_cross));

    Ok(())
}

fn measure_breakdown(
    suite: &CompiledCross,
    base_facts: &BTreeMap<String, Vec<FactInstance>>,
    runs: usize,
) -> Result<(Vec<Row>, Duration), String> {
    let step_count = suite.cross_plan.steps.len();
    let mut step_samples: Vec<Vec<Duration>> = vec![Vec::with_capacity(runs); step_count];
    let mut group_samples = Vec::with_capacity(runs);
    let mut query_samples = Vec::with_capacity(runs);
    let mut req_samples = Vec::with_capacity(runs);
    let mut total_samples = Vec::with_capacity(runs);
    let mut sink = 0usize;

    for iter in 0..(WARMUP_RUNS + runs) {
        let mut facts = base_facts.clone();
        let record = iter >= WARMUP_RUNS;
        let total_start = Instant::now();

        for (idx, step) in suite.cross_plan.steps.iter().enumerate() {
            let one_step = CrossEvalPlan {
                steps: vec![step.clone()],
                dependencies: vec![Vec::new()],
            };

            let start = Instant::now();

            evaluate_cross_plan(&one_step, &suite.plans, &suite.derives, &mut facts)
                .map_err(|errs| format!("Cross step failed: {} error(s).", errs.len()))?;

            let elapsed = start.elapsed();

            if record {
                step_samples[idx].push(elapsed);
            }
        }

        let start = Instant::now();
        let group_diags = evaluate_groups(&suite.groups, &facts)
            .map_err(|errs| format!("Group eval failed: {} error(s).", errs.len()))?;

        let group_elapsed = start.elapsed();

        let start = Instant::now();
        let query_diags = evaluate_queries(&suite.queries, &facts)
            .map_err(|errs| format!("Query eval failed: {} error(s).", errs.len()))?;

        let query_elapsed = start.elapsed();

        let start = Instant::now();
        let req_diags = evaluate_require_any(&suite.require_any, &facts);
        let req_elapsed = start.elapsed();

        let total_elapsed = total_start.elapsed();

        sink = sink.wrapping_add(group_diags.len() + query_diags.len() + req_diags.len());

        if record {
            group_samples.push(group_elapsed);
            query_samples.push(query_elapsed);
            req_samples.push(req_elapsed);
            total_samples.push(total_elapsed);
        }
    }

    std::hint::black_box(sink);

    let mut rows = Vec::with_capacity(step_count + 4);

    for (idx, step) in suite.cross_plan.steps.iter().enumerate() {
        let (label, kind) = describe_step(step, suite);

        rows.push(Row {
            label,
            kind,
            median: median(&mut step_samples[idx]),
        });
    }

    rows.push(Row {
        label: "evaluate_groups".to_string(),
        kind: "group",
        median: median(&mut group_samples),
    });
    rows.push(Row {
        label: "evaluate_queries".to_string(),
        kind: "for each",
        median: median(&mut query_samples),
    });
    rows.push(Row {
        label: "evaluate_require_any".to_string(),
        kind: "require any",
        median: median(&mut req_samples),
    });
    let total_cross = median(&mut total_samples);

    rows.push(Row {
        label: "TOTAL cross phase".to_string(),
        kind: "sum",
        median: total_cross,
    });

    Ok((rows, total_cross))
}

fn describe_step(step: &CrossEvalStep, suite: &CompiledCross) -> (String, &'static str) {
    match step {
        CrossEvalStep::FactField {
            source,
            fact,
            source_index,
            fact_index,
            field_index,
        } => {
            let field = &suite.plans[*source_index].facts[*fact_index].deferred_computed[*field_index];
            (format!("{source}.{fact}.{}", field.name), "deferred field")
        }
        CrossEvalStep::Derive(index) => {
            let rule = &suite.derives[*index];
            (format!("{}.{}", rule.output_source, rule.output_fact), "derive")
        }
    }
}

fn extract_all_facts(
    suite: &CompiledCross,
    sources: &SourceTable,
) -> Result<BTreeMap<String, Vec<FactInstance>>, String> {
    let mut facts_by_source: BTreeMap<String, Vec<FactInstance>> = BTreeMap::new();

    for plan in &suite.plans {
        let mut plan_facts = Vec::new();

        for file in sources.iter() {
            if !plan.matches_path(file.path()) {
                continue;
            }

            let out = evaluate_source_with_facts(plan, file, true)
                .map_err(|errs| format!("Eval failed: {} error(s).", errs.len()))?;

            plan_facts.extend(out.facts);
        }

        let name = suite.interner.resolve(plan.name).to_string();

        facts_by_source.insert(name, plan_facts);
    }

    Ok(facts_by_source)
}

fn compile_cross_suite() -> Result<CompiledCross, String> {
    let ast = parse_definition_file(CROSS_FACT_RULES).map_err(|err| err.message)?;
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
    let groups = lower_group_rules_with_defines(&ast.group_rules, &plans, &derives, &defines, &mut interner)
        .map_err(|err| err.message)?;

    let queries = lower_query_rules_with_defines(&ast.query_rules, &plans, &derives, &defines, &mut interner)
        .map_err(|err| err.message)?;

    let require_any =
        lower_require_any_rules(&ast.require_any_rules, &plans, &derives, &mut interner).map_err(|err| err.message)?;

    Ok(CompiledCross {
        plans,
        derives,
        cross_plan,
        groups,
        queries,
        require_any,
        interner,
    })
}

fn render_table(rows: &[Row], total: Duration) -> String {
    let mut table = Table::new().columns([
        Column::left("Step"),
        Column::left("Kind"),
        Column::right("Med ms"),
        Column::right("% of cross"),
    ]);

    for row in rows {
        let pct = if total.is_zero() {
            0.0
        } else {
            (row.median.as_secs_f64() / total.as_secs_f64()) * 100.0
        };

        table.row([
            row.label.clone(),
            row.kind.to_string(),
            format!("{:.2}", row.median.as_secs_f64() * 1000.0),
            format!("{pct:.1}%"),
        ]);
    }

    table.render()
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

fn build_cross_sources(target_files: usize) -> (SourceTable, u64) {
    let mut table = SourceTable::new();
    let mut total_bytes = 0u64;
    let mut matched = 0usize;

    let license = "Benchmark license.\n";

    total_bytes += license.len() as u64;
    table.add("LICENSE", license);
    matched += 1;

    let cluster_size = 8;
    let mut svc_idx = 0;

    while matched < target_files {
        let cluster = svc_idx / cluster_size;
        let slot = svc_idx % cluster_size;
        let dir = format!("clusters/c{cluster:03}");

        let svc = build_cross_service_file(cluster, slot);

        total_bytes += svc.len() as u64;
        table.add(format!("{dir}/svc_{slot:02}.svc"), svc);
        matched += 1;

        if matched < target_files {
            let tok = format!("// Tokens for c{cluster:03}.\ntoken base_{cluster}_{slot} \"/v1/c{cluster}\"\n");

            total_bytes += tok.len() as u64;
            table.add(format!("{dir}/tok_{slot:02}.tok"), tok);
            matched += 1;
        }

        if matched < target_files {
            let doc = if slot % 4 == 0 {
                format!("// No doc for entry_{cluster}_{slot}.\n")
            } else {
                format!("// Docs.\ndoc entry_{cluster}_{slot}\n")
            };

            total_bytes += doc.len() as u64;
            table.add(format!("{dir}/doc_{slot:02}.doc"), doc);
            matched += 1;
        }

        if matched < target_files {
            let next_slot = if slot == cluster_size - 1 { 0 } else { slot + 1 };
            let dep = if slot == cluster_size - 1 && cluster % 6 != 0 {
                format!("// Leaf node.\nedge n_{cluster}_{slot} -> leaf_{cluster}\n")
            } else {
                format!("// Cluster edge.\nedge n_{cluster}_{slot} -> n_{cluster}_{next_slot}\n")
            };

            total_bytes += dep.len() as u64;
            table.add(format!("{dir}/dep_{slot:02}.dep"), dep);
            matched += 1;
        }

        svc_idx += 1;
    }

    (table, total_bytes)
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

const CROSS_FACT_RULES: &str = r#"files ServiceFiles = "**/*.svc"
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
"#;

#[cfg(test)]
mod tests {
    use super::{build_cross_sources, compile_cross_suite, extract_all_facts};

    #[test]
    fn compile_cross_suite_builds_non_empty_cross_plan() {
        // Arrange.
        let suite = compile_cross_suite().unwrap();

        // Act.
        let step_count = suite.cross_plan.steps.len();

        // Assert.
        assert!(step_count > 0);
    }

    #[test]
    fn build_cross_sources_matches_requested_count() {
        // Arrange.
        let expected = 21;

        // Act.
        let (table, bytes) = build_cross_sources(expected);

        // Assert.
        assert_eq!((table.iter().count(), bytes > 0), (expected, true));
    }

    #[test]
    fn extract_all_facts_populates_services_and_graph() {
        // Arrange.
        let suite = compile_cross_suite().unwrap();
        let (sources, _) = build_cross_sources(25);

        // Act.
        let facts = extract_all_facts(&suite, &sources).unwrap();

        // Assert.
        assert!(facts.contains_key("Services") && facts.contains_key("Graph"));
    }
}
