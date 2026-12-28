// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Evaluator for cross-file and cross-source `require` / `forbid matching` join rules.
use std::collections::{BTreeMap, HashMap, HashSet};

use super::join_exemption::Exemptions;
use super::{EvalError, FactInstance};
use crate::{Diagnostic, JoinKind, JoinRule, Span, Value};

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

        let right = RightFacts::collect(rule, right_all, &mut errors);

        let mut left_facts: Vec<&FactInstance> = left_all
            .iter()
            .filter(|fact| fact.fact_name == rule.left_fact)
            .collect();
        left_facts.sort_by(|a, b| {
            a.file_path
                .cmp(&b.file_path)
                .then_with(|| a.span.start.cmp(&b.span.start))
        });

        let exemptions = Exemptions::collect(rule, facts_by_source, &mut errors);

        for fact in left_facts {
            if exemptions.exempts(rule, fact, &mut errors) {
                continue;
            }

            let Some(matched) = right.matches(rule, fact, &mut errors) else {
                continue;
            };
            let violated = match rule.kind {
                JoinKind::Require => !matched,
                JoinKind::Forbid => matched,
            };

            if violated {
                let values = build_template_values(fact, &template_fields(rule, fact));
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

/// Right-hand facts indexed for the relation a join rule uses.
enum RightFacts<'a> {
    /// Composite key tuples of every right fact (`matching ... on (...)`).
    Keys(HashSet<Vec<String>>),

    /// Right fact spans grouped by file path (`within`).
    Spans(HashMap<&'a str, Vec<Span>>),
}

impl<'a> RightFacts<'a> {
    fn collect(rule: &JoinRule, right_all: &'a [FactInstance], errors: &mut Vec<EvalError>) -> Self {
        let facts = right_all.iter().filter(|fact| fact.fact_name == rule.right_fact);

        if rule.within {
            let mut spans: HashMap<&str, Vec<Span>> = HashMap::new();

            for fact in facts {
                spans.entry(fact.file_path.as_str()).or_default().push(fact.span);
            }

            return Self::Spans(spans);
        }

        Self::Keys(
            facts
                .filter_map(|fact| extract_key(fact, &rule.on, rule.id, errors))
                .collect(),
        )
    }

    /// Returns whether `fact` has a counterpart, or `None` when its join key cannot be read.
    fn matches(&self, rule: &JoinRule, fact: &FactInstance, errors: &mut Vec<EvalError>) -> Option<bool> {
        match self {
            Self::Keys(keys) => extract_key(fact, &rule.on, rule.id, errors).map(|key| keys.contains(&key)),
            Self::Spans(spans) => Some(is_within(
                spans,
                fact,
                rule.left_source == rule.right_source && rule.left_fact == rule.right_fact,
            )),
        }
    }
}

/// A fact is within another when it lies in the same file inside the other's span; a fact never contains itself.
fn is_within(spans: &HashMap<&str, Vec<Span>>, fact: &FactInstance, same_kind: bool) -> bool {
    spans.get(fact.file_path.as_str()).is_some_and(|candidates| {
        candidates.iter().any(|outer| {
            outer.start <= fact.span.start && fact.span.end <= outer.end && !(same_kind && *outer == fact.span)
        })
    })
}

/// Fields available to message templates: the join keys, or every field of the left fact for `within` joins.
fn template_fields(rule: &JoinRule, fact: &FactInstance) -> Vec<String> {
    if rule.within {
        fact.fields.keys().cloned().collect()
    } else {
        rule.on.clone()
    }
}

pub(super) fn extract_key(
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

    #[test]
    fn evaluate_joins_forbid_within_reports_fact_inside_other_fact() {
        // Arrange.
        let def = r#"
source Rego from "**/*.rego" {
  fact AllowRule match "allow" "if" body:braces
  fact SharedUse match "shared" "." name:ident
}

warn SHARED_IN_ALLOW
  forbid Rego.SharedUse within Rego.AllowRule
  message "shared.{name} used inside allow."
"#;
        let files = [(
            "Rego",
            [("a.rego", "allow if { shared.x }\nother if { shared.y }")].as_slice(),
        )];

        // Act.
        let (diagnostics, _) = run_join_def(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["shared.x used inside allow."]);
    }

    #[test]
    fn evaluate_joins_require_within_reports_fact_outside_other_facts() {
        // Arrange.
        let def = r#"
source Rego from "**/*.rego" {
  fact AllowRule match "allow" "if" body:braces
  fact SharedUse match "shared" "." name:ident
}

warn SHARED_OUTSIDE_ALLOW
  require Rego.SharedUse within Rego.AllowRule
  message "shared.{name} used outside allow."
"#;
        let files = [(
            "Rego",
            [("a.rego", "allow if { shared.x }\nother if { shared.y }")].as_slice(),
        )];

        // Act.
        let (diagnostics, _) = run_join_def(def, &files);

        // Assert.
        let messages: Vec<&str> = diagnostics.iter().map(|diag| diag.message.as_str()).collect();

        assert_eq!(messages, vec!["shared.y used outside allow."]);
    }

    #[test]
    fn evaluate_joins_within_ignores_containers_in_other_files() {
        // Arrange.
        let def = r#"
source Rego from "**/*.rego" {
  fact AllowRule match "allow" "if" body:braces
  fact SharedUse match "shared" "." name:ident
}

warn SHARED_IN_ALLOW
  forbid Rego.SharedUse within Rego.AllowRule
  message "hit"
"#;
        let files = [(
            "Rego",
            [("a.rego", "allow if { x }"), ("b.rego", "shared.y")].as_slice(),
        )];

        // Act.
        let (diagnostics, _) = run_join_def(def, &files);

        // Assert.
        assert!(diagnostics.is_empty());
    }

    #[test]
    fn evaluate_joins_within_same_fact_kind_does_not_match_itself() {
        // Arrange.
        let def = r#"
source Rego from "**/*.rego" {
  fact Call match "call" "(" ")"
}

warn SELF
  forbid Rego.Call within Rego.Call
  message "hit"
"#;
        let files = [("Rego", [("a.rego", "call ( )")].as_slice())];

        // Act.
        let (diagnostics, _) = run_join_def(def, &files);

        // Assert.
        assert!(diagnostics.is_empty());
    }

    const EXEMPT_SOURCES: &str = r#"
source Api from "**/*.api" {
  fact Endpoint match verb:ident path:ident
}

source Docs from "**/*.docs" {
  fact Doc match verb:ident path:ident
}

source Skip from "**/*.skip" {
  fact Waiver match path:ident
}
"#;

    fn run_exempt(rule: &str) -> Vec<String> {
        let def = format!("{EXEMPT_SOURCES}\n{rule}");
        let files = [
            ("Api", [("a.api", "GET users; PUT users; GET admin")].as_slice()),
            ("Docs", [("a.docs", "GET health")].as_slice()),
            ("Skip", [("a.skip", "admin")].as_slice()),
        ];
        let (diagnostics, _) = run_join_def(&def, &files);

        diagnostics.into_iter().map(|diag| diag.message).collect()
    }

    #[test]
    fn evaluate_joins_unless_condition_skips_left_fact_when_condition_holds() {
        // Arrange.
        let rule = r#"
error UNDOCUMENTED
  require Api.Endpoint matching Docs.Doc on (verb, path)
  unless verb == "PUT"
  message "{verb} {path} undocumented."
"#;

        // Act.
        let messages = run_exempt(rule);

        // Assert.
        assert_eq!(messages, vec!["GET users undocumented.", "GET admin undocumented."]);
    }

    #[test]
    fn evaluate_joins_unless_matching_skips_left_fact_when_other_fact_exists() {
        // Arrange.
        let rule = r#"
error UNDOCUMENTED
  require Api.Endpoint matching Docs.Doc on (verb, path)
  unless matching Skip.Waiver on (path)
  message "{verb} {path} undocumented."
"#;

        // Act.
        let messages = run_exempt(rule);

        // Assert.
        assert_eq!(messages, vec!["GET users undocumented.", "PUT users undocumented."]);
    }

    #[test]
    fn evaluate_joins_unless_clauses_skip_left_fact_when_any_clause_applies() {
        // Arrange.
        let rule = r#"
error UNDOCUMENTED
  require Api.Endpoint matching Docs.Doc on (verb, path)
  unless verb == "PUT"
  unless matching Skip.Waiver on (path)
  message "{verb} {path} undocumented."
"#;

        // Act.
        let messages = run_exempt(rule);

        // Assert.
        assert_eq!(messages, vec!["GET users undocumented."]);
    }

    #[test]
    fn evaluate_joins_unless_condition_skips_forbid_match() {
        // Arrange.
        let rule = r#"
error WAIVED_ONLY
  forbid Api.Endpoint matching Skip.Waiver on (path)
  unless verb == "GET"
  message "{path} is waived."
"#;

        // Act.
        let messages = run_exempt(rule);

        // Assert.
        assert!(messages.is_empty());
    }
}
