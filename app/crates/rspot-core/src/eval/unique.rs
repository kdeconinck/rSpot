// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Cross-file uniqueness evaluator for `unique <Fact> by (a, b)` rules.
use std::collections::{BTreeMap, HashSet};

use super::{EvalError, FactInstance};
use crate::{Diagnostic, SourcePlan, Value};

/// Evaluates all `unique` rules in `plan` across the combined `facts` extracted from every file.
pub fn evaluate_unique(plan: &SourcePlan, facts: &[FactInstance]) -> Result<Vec<Diagnostic>, Vec<EvalError>> {
    if plan.unique_rules.is_empty() || facts.is_empty() {
        return Ok(Vec::new());
    }

    let mut diagnostics = Vec::new();
    let mut errors = Vec::new();

    for rule in &plan.unique_rules {
        evaluate_unique_rule(rule, facts, &mut diagnostics, &mut errors);
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(diagnostics)
}

fn evaluate_unique_rule(
    rule: &crate::UniqueRule,
    facts: &[FactInstance],
    diagnostics: &mut Vec<Diagnostic>,
    errors: &mut Vec<EvalError>,
) {
    let mut seen: HashSet<Vec<String>> = HashSet::new();
    let mut candidates: Vec<&FactInstance> = facts
        .iter()
        .filter(|fact| fact.fact_name == rule.fact_name && !rule.is_excluded(&fact.file_path))
        .collect();

    candidates.sort_by(|a, b| {
        a.file_path
            .cmp(&b.file_path)
            .then_with(|| a.span.start.cmp(&b.span.start))
    });

    for fact in candidates {
        let Some(key) = extract_unique_key(rule, fact, errors) else {
            continue;
        };

        if !seen.insert(key) {
            diagnostics.push(build_duplicate_diagnostic(rule, fact));
        }
    }
}

fn extract_unique_key(
    rule: &crate::UniqueRule,
    fact: &FactInstance,
    errors: &mut Vec<EvalError>,
) -> Option<Vec<String>> {
    let mut key = Vec::with_capacity(rule.keys.len());
    let mut missing = false;

    for field in &rule.keys {
        let Some(value) = fact.get(field) else {
            errors.push(EvalError::for_rule(
                fact.file_path.to_string(),
                fact.span,
                rule.id,
                format!("missing key field '{field}' on fact '{}'", fact.fact_name),
            ));

            missing = true;

            continue;
        };

        key.push(value_key(&value));
    }

    (!missing).then_some(key)
}

fn build_duplicate_diagnostic(rule: &crate::UniqueRule, fact: &FactInstance) -> Diagnostic {
    let mut values = BTreeMap::new();

    for field in &rule.keys {
        if let Some(value) = fact.get(field) {
            values.insert(field.clone(), value);
        }
    }

    Diagnostic {
        rule_id: rule.id,
        severity: rule.severity,
        location: Some(crate::DiagnosticLocation {
            source: fact.source_id,
            span: fact.span,
        }),
        message: rule.message.render_values(&values),
        why: rule.why.as_ref().map(|tpl| tpl.render_values(&values)),
        fix: None,
    }
}

fn value_key(value: &Value) -> String {
    match value {
        Value::Str(text) | Value::IntText(text) => text.clone(),
        Value::Int(num) => num.to_string(),
        Value::Bool(flag) => flag.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::evaluate_unique;
    use crate::{Interner, SourceTable, extract_facts, lower_source, parse_definition};

    fn run_unique(definition: &str, files: &[(&str, &str)]) -> (Vec<crate::Diagnostic>, SourceTable) {
        let ast = parse_definition(definition).unwrap();
        let mut interner = Interner::new();
        let plan = lower_source(&ast, &mut interner).unwrap();
        let mut sources = SourceTable::new();
        let mut facts = Vec::new();

        for &(path, text) in files {
            let id = sources.add(path, text);

            facts.extend(extract_facts(&plan, sources.get(id)).unwrap());
        }

        let diagnostics = evaluate_unique(&plan, &facts).unwrap();

        (diagnostics, sources)
    }

    const DEF: &str = r#"
source cs from "**/*.cs" {
  ignore strings "\""
  fact Route match verb:("MapGet" | "MapPost") "(" route:str ")" {
    clean_route = route.unquote()
  }

  error DUP_ROUTE
    unique Route by (verb, clean_route)
    message "Duplicate '{verb} {clean_route}'."
}
"#;

    #[test]
    fn evaluate_unique_same_file_duplicate_reports_diagnostic() {
        // Arrange.
        let files = [("Routes.cs", "MapGet(\"/items\"); MapGet(\"/items\");")];

        // Act.
        let (diagnostics, _) = run_unique(DEF, &files);

        // Assert.
        assert_eq!(
            (diagnostics.len(), diagnostics[0].message.as_str()),
            (1, "Duplicate 'MapGet /items'.")
        );
    }

    #[test]
    fn evaluate_unique_cross_file_duplicate_reports_second_file() {
        // Arrange.
        let files = [("A.cs", "MapGet(\"/items\");"), ("B.cs", "MapGet(\"/items\");")];

        // Act.
        let (diagnostics, sources) = run_unique(DEF, &files);

        // Assert.
        assert_eq!(
            (
                diagnostics.len(),
                sources.get(diagnostics[0].location.unwrap().source).path()
            ),
            (1, "B.cs")
        );
    }

    #[test]
    fn evaluate_unique_distinct_partial_keys_report_no_diagnostics() {
        // Arrange.
        let files = [
            ("A.cs", "MapGet(\"/items\");"),
            ("B.cs", "MapPost(\"/items\");"),
            ("C.cs", "MapGet(\"/users\");"),
        ];

        // Act.
        let (diagnostics, _) = run_unique(DEF, &files);

        // Assert.
        assert!(diagnostics.is_empty());
    }

    #[test]
    fn evaluate_unique_dotted_file_dir_scopes_duplicates_per_directory() {
        // Arrange.
        let def = r#"
source policy from "**/*.policy" {
  fact Rule match "rule" name:ident
  error DUP_RULE
    unique Rule by (file.dir, name)
    message "Duplicate '{name}' in '{file.dir}'."
}
"#;
        let files = [
            ("pkg-a/one.policy", "rule allow"),
            ("pkg-a/two.policy", "rule allow"),
            ("pkg-b/one.policy", "rule allow"),
        ];

        // Act.
        let (diagnostics, sources) = run_unique(def, &files);

        // Assert.
        assert_eq!(
            (
                diagnostics.len(),
                sources.get(diagnostics[0].location.unwrap().source).path(),
                diagnostics[0].message.as_str()
            ),
            (1, "pkg-a/two.policy", "Duplicate 'allow' in 'pkg-a'.")
        );
    }

    #[test]
    fn evaluate_unique_missing_key_field_returns_eval_error() {
        // Arrange.
        let def = r#"
source policy from "**/*.policy" {
  fact Rule match "rule" name:ident
  error DUP_RULE
    unique Rule by (name)
    message "Duplicate."
}
"#;
        let ast = parse_definition(def).unwrap();
        let mut interner = Interner::new();
        let plan = lower_source(&ast, &mut interner).unwrap();
        let mut sources = SourceTable::new();
        let id = sources.add("a.policy", "rule allow");
        let mut facts = extract_facts(&plan, sources.get(id)).unwrap();
        facts[0].fields.clear();

        // Act.
        let result = evaluate_unique(&plan, &facts);

        // Assert.
        let errors = result.unwrap_err();

        assert!(errors.len() == 1 && errors[0].message.contains("missing key field 'name'"));
    }
}
