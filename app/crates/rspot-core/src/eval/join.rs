// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Evaluator for cross-file and cross-source `require` / `forbid matching` join rules.
use std::collections::{BTreeMap, HashSet};

use super::{EvalError, FactInstance};
use crate::{Diagnostic, JoinKind, JoinRule, Value};

/// Evaluates all `join_rules` after every referenced source has finished extracting its facts.
pub fn evaluate_joins(
    join_rules: &[JoinRule],
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
) -> Result<Vec<Diagnostic>, Vec<EvalError>> {
    let mut diagnostics = Vec::new();
    let mut errors = Vec::new();

    for rule in join_rules {
        let Some(left_all) = facts_by_source.get(&rule.left_source) else {
            continue;
        };
        let empty = Vec::new();
        let right_all = facts_by_source.get(&rule.right_source).unwrap_or(&empty);

        let mut right_keys: HashSet<Vec<String>> = HashSet::new();

        for fact in right_all.iter().filter(|fact| fact.fact_name == rule.right_fact) {
            if let Some(key) = extract_key(fact, &rule.on, rule.id, &mut errors) {
                right_keys.insert(key);
            }
        }

        let mut left_facts: Vec<&FactInstance> = left_all
            .iter()
            .filter(|fact| fact.fact_name == rule.left_fact)
            .collect();
        left_facts.sort_by(|a, b| {
            a.file_path
                .cmp(&b.file_path)
                .then_with(|| a.span.start.cmp(&b.span.start))
        });

        for fact in left_facts {
            let Some(key) = extract_key(fact, &rule.on, rule.id, &mut errors) else {
                continue;
            };
            let matched = right_keys.contains(&key);
            let violated = match rule.kind {
                JoinKind::Require => !matched,
                JoinKind::Forbid => matched,
            };

            if violated {
                let values = build_template_values(fact, &rule.on);
                diagnostics.push(Diagnostic {
                    rule_id: rule.id,
                    severity: rule.severity,
                    source: fact.source_id,
                    span: fact.span,
                    message: rule.message.render_values(&values),
                    why: rule.why.as_ref().map(|tpl| tpl.render_values(&values)),
                });
            }
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(diagnostics)
}

fn extract_key(
    fact: &FactInstance,
    fields: &[String],
    rule_id: crate::Symbol,
    errors: &mut Vec<EvalError>,
) -> Option<Vec<String>> {
    let mut key = Vec::with_capacity(fields.len());

    for field in fields {
        let Some(val) = fact.get(field) else {
            errors.push(EvalError::for_rule(
                fact.file_path.clone(),
                fact.span,
                rule_id,
                format!("missing join key field '{field}' on fact '{}'", fact.fact_name),
            ));
            continue;
        };

        key.push(match val {
            Value::Str(text) => text,
            Value::Int(num) => num.to_string(),
            Value::Bool(flag) => flag.to_string(),
        });
    }

    (key.len() == fields.len()).then_some(key)
}

fn build_template_values(fact: &FactInstance, keys: &[String]) -> BTreeMap<String, Value> {
    let mut values = BTreeMap::new();

    for meta in ["file.path", "file.dir", "file.name", "file.ext", "line", "span"] {
        if let Some(val) = fact.get(meta) {
            values.insert(meta.to_string(), val);
        }
    }

    for field in keys {
        if let Some(val) = fact.get(field) {
            values.insert(field.clone(), val);
        }
    }

    values
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::evaluate_joins;
    use crate::{Interner, SourceTable, extract_facts, lower_join_rules, lower_source, parse_definition_file};

    fn run_join_def(
        definition: &str,
        files_by_source: &[(&str, &[(&str, &str)])],
    ) -> (Vec<crate::Diagnostic>, SourceTable) {
        let parsed = parse_definition_file(definition).unwrap();
        let mut interner = Interner::new();
        let mut plans = Vec::new();
        let mut sources = SourceTable::new();
        let mut facts_by_source = BTreeMap::new();

        for source_ast in parsed.all_sources() {
            let plan = lower_source(source_ast, &mut interner).unwrap();
            let mut extracted = Vec::new();

            if let Some((_, files)) = files_by_source.iter().find(|(name, _)| *name == source_ast.name) {
                for &(path, text) in *files {
                    let id = sources.add(path, text);
                    extracted.extend(extract_facts(&plan, sources.get(id)).unwrap());
                }
            }

            facts_by_source.insert(source_ast.name.clone(), extracted);
            plans.push(plan);
        }

        let joins = lower_join_rules(&parsed.join_rules, &plans, &mut interner).unwrap();
        let diagnostics = evaluate_joins(&joins, &facts_by_source).unwrap();

        (diagnostics, sources)
    }

    #[test]
    fn evaluate_joins_require_reports_missing_companion_file() {
        // Arrange.
        let def = r#"
source AppSettings from "**/appsettings.json" {
  fact Settings match "{"
}

source DevAppSettings from "**/appsettings.Development.json" {
  fact DevSettings match "{"
}

warn MISSING_DEV
  require AppSettings.Settings matching DevAppSettings.DevSettings on (file.dir)
  message "Missing dev settings in '{file.dir}'."
"#;
        let files = [
            (
                "AppSettings",
                [("svc-a/appsettings.json", "{}"), ("svc-b/appsettings.json", "{}")].as_slice(),
            ),
            (
                "DevAppSettings",
                [("svc-a/appsettings.Development.json", "{}")].as_slice(),
            ),
        ];

        // Act.
        let (diagnostics, sources) = run_join_def(def, &files);

        // Assert.
        assert_eq!(
            (
                diagnostics.len(),
                sources.get(diagnostics[0].source).path(),
                diagnostics[0].message.as_str()
            ),
            (1, "svc-b/appsettings.json", "Missing dev settings in 'svc-b'.")
        );
    }

    #[test]
    fn evaluate_joins_forbid_reports_cross_source_match() {
        // Arrange.
        let def = r#"
source Api from "**/*.api" {
  fact Endpoint match verb:ident path:ident
}

source Blocked from "**/*.block" {
  fact Denied match verb:ident path:ident
}

error BLOCKED_ENDPOINT
  forbid Api.Endpoint matching Blocked.Denied on (verb, path)
  message "Endpoint '{verb} {path}' is blocked."
"#;
        let files = [
            ("Api", [("routes.api", "GET users; POST health")].as_slice()),
            ("Blocked", [("deny.block", "GET users")].as_slice()),
        ];

        // Act.
        let (diagnostics, _) = run_join_def(def, &files);

        // Assert.
        assert_eq!(
            (diagnostics.len(), diagnostics[0].message.as_str()),
            (1, "Endpoint 'GET users' is blocked.")
        );
    }
}
