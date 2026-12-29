// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Evaluator for cross-file and cross-source `require` / `forbid` join rules.
use std::collections::{BTreeMap, HashMap, HashSet};

use super::join_exemption::Exemptions;
use super::{EvalError, FactInstance};
use crate::{Diagnostic, JoinKind, JoinRelation, JoinRule, Value};

/// Implicit metadata keys exposed on every fact in join templates and `unless` conditions.
pub(super) const META_FIELDS: [&str; 9] = [
    "file.path",
    "file.dir",
    "file.name",
    "file.ext",
    "line",
    "end_line",
    "start",
    "end",
    "span",
];

/// Evaluates all `join_rules` after every referenced source has finished extracting its facts.
pub fn evaluate_joins(
    join_rules: &[JoinRule],
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
) -> Result<Vec<Diagnostic>, Vec<EvalError>> {
    let mut diagnostics = Vec::new();
    let mut errors = Vec::new();

    for rule in join_rules {
        evaluate_join_rule(rule, facts_by_source, &mut diagnostics, &mut errors);
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(diagnostics)
}

fn evaluate_join_rule(
    rule: &JoinRule,
    facts_by_source: &BTreeMap<String, Vec<FactInstance>>,
    diagnostics: &mut Vec<Diagnostic>,
    errors: &mut Vec<EvalError>,
) {
    let Some(left_all) = facts_by_source.get(&rule.left_source) else {
        return;
    };
    let empty = Vec::new();
    let right_all = facts_by_source.get(&rule.right_source).unwrap_or(&empty);
    let left_facts = sorted_left_facts(left_all, &rule.left_fact);
    let exemptions = Exemptions::collect(rule, facts_by_source, errors);
    let ctx = JoinRuleCtx {
        rule,
        right_all,
        exemptions: &exemptions,
    };

    if rule.relation == JoinRelation::Matching {
        evaluate_matching_join(&ctx, left_facts, diagnostics, errors);
    } else {
        evaluate_positional_join(&ctx, left_facts, diagnostics, errors);
    }
}

struct JoinRuleCtx<'a> {
    rule: &'a JoinRule,
    right_all: &'a [FactInstance],
    exemptions: &'a Exemptions<'a>,
}

fn sorted_left_facts<'a>(left_all: &'a [FactInstance], fact_name: &str) -> Vec<&'a FactInstance> {
    let mut left_facts: Vec<&FactInstance> = left_all.iter().filter(|fact| fact.fact_name == fact_name).collect();
    left_facts.sort_by(|a, b| {
        a.file_path
            .cmp(&b.file_path)
            .then_with(|| a.span.start.cmp(&b.span.start))
    });

    left_facts
}

fn evaluate_matching_join(
    ctx: &JoinRuleCtx<'_>,
    left_facts: Vec<&FactInstance>,
    diagnostics: &mut Vec<Diagnostic>,
    errors: &mut Vec<EvalError>,
) {
    let rule = ctx.rule;
    let left_keys: Vec<Option<Vec<String>>> = left_facts
        .iter()
        .map(|fact| extract_key(fact, &rule.on, rule.id, errors))
        .collect();
    let needed: HashSet<&[String]> = left_keys.iter().filter_map(|key| key.as_deref()).collect();
    let matched_keys = collect_matching_right_keys(&rule.right_fact, &rule.on, rule.id, ctx.right_all, &needed, errors);

    for (fact, maybe_key) in left_facts.into_iter().zip(left_keys) {
        let Some(key) = maybe_key else {
            continue;
        };
        let matched = matched_keys.contains(&key);
        if is_join_violated(rule.kind, matched) && !ctx.exemptions.exempts(rule, fact, None, errors) {
            diagnostics.push(build_join_diagnostic(rule, fact, None));
        }
    }
}

fn evaluate_positional_join(
    ctx: &JoinRuleCtx<'_>,
    left_facts: Vec<&FactInstance>,
    diagnostics: &mut Vec<Diagnostic>,
    errors: &mut Vec<EvalError>,
) {
    let rule = ctx.rule;
    let same_kind = rule.left_source == rule.right_source && rule.left_fact == rule.right_fact;
    let right = RightFacts::collect(
        rule.relation,
        &rule.right_fact,
        &rule.on,
        rule.id,
        ctx.right_all,
        errors,
    );

    for fact in left_facts {
        let Some((matched, parent)) = right.match_fact(rule.relation, &rule.on, rule.id, fact, same_kind, errors)
        else {
            continue;
        };
        if !is_join_violated(rule.kind, matched) {
            continue;
        }

        let exposed_parent = (rule.kind == JoinKind::Forbid && rule.relation == JoinRelation::Within)
            .then_some(parent)
            .flatten();

        if !ctx.exemptions.exempts(rule, fact, exposed_parent, errors) {
            diagnostics.push(build_join_diagnostic(rule, fact, exposed_parent));
        }
    }
}

fn is_join_violated(kind: JoinKind, matched: bool) -> bool {
    match kind {
        JoinKind::Require => !matched,
        JoinKind::Forbid => matched,
    }
}

fn build_join_diagnostic(rule: &JoinRule, fact: &FactInstance, parent: Option<&FactInstance>) -> Diagnostic {
    let values = build_template_values(fact, parent);

    Diagnostic {
        rule_id: rule.id,
        severity: rule.severity,
        location: Some(crate::DiagnosticLocation {
            source: fact.source_id,
            span: fact.span,
        }),
        message: rule.message.render_values(&values),
        why: rule.why.as_ref().map(|tpl| tpl.render_values(&values)),
    }
}

/// Right-hand facts indexed for the relation a join rule or exemption uses.
pub(super) enum RightFacts<'a> {
    /// Composite key tuples of every right fact (`matching ... on (...)`).
    Keys(HashSet<Vec<String>>),

    /// Right facts grouped by file path for positional relations.
    ByFile(HashMap<&'a str, Vec<&'a FactInstance>>),
}

impl<'a> RightFacts<'a> {
    pub(super) fn collect(
        relation: JoinRelation,
        right_fact: &str,
        on: &[String],
        rule_id: crate::Symbol,
        right_all: &'a [FactInstance],
        errors: &mut Vec<EvalError>,
    ) -> Self {
        let facts = right_all.iter().filter(|fact| fact.fact_name == right_fact);

        if relation != JoinRelation::Matching {
            let mut by_file: HashMap<&str, Vec<&FactInstance>> = HashMap::new();

            for fact in facts {
                by_file.entry(&*fact.file_path).or_default().push(fact);
            }

            return Self::ByFile(by_file);
        }

        Self::Keys(
            facts
                .filter_map(|fact| extract_key(fact, on, rule_id, errors))
                .collect(),
        )
    }

    /// Returns whether `fact` matches and (for `within`) its innermost enclosing right fact.
    pub(super) fn match_fact(
        &self,
        relation: JoinRelation,
        on: &[String],
        rule_id: crate::Symbol,
        fact: &FactInstance,
        same_kind: bool,
        errors: &mut Vec<EvalError>,
    ) -> Option<(bool, Option<&'a FactInstance>)> {
        match self {
            Self::Keys(keys) => extract_key(fact, on, rule_id, errors).map(|key| (keys.contains(&key), None)),
            Self::ByFile(by_file) => {
                let candidates = by_file.get(&*fact.file_path).map_or(&[][..], Vec::as_slice);

                if relation == JoinRelation::Within {
                    let parent = find_innermost_container(candidates, fact, same_kind);

                    return Some((parent.is_some(), parent));
                }

                Some((matches_positional(relation, candidates, fact, same_kind), None))
            }
        }
    }
}

/// Finds the innermost enclosing right fact in the same file; a fact never contains itself.
fn find_innermost_container<'a>(
    candidates: &[&'a FactInstance],
    fact: &FactInstance,
    same_kind: bool,
) -> Option<&'a FactInstance> {
    candidates
        .iter()
        .copied()
        .filter(|outer| {
            outer.span.start <= fact.span.start
                && fact.span.end <= outer.span.end
                && !(same_kind && outer.span == fact.span)
        })
        .min_by_key(|outer| (outer.span.end - outer.span.start, std::cmp::Reverse(outer.span.start)))
}

fn matches_positional(
    relation: JoinRelation,
    candidates: &[&FactInstance],
    fact: &FactInstance,
    same_kind: bool,
) -> bool {
    candidates.iter().any(|other| {
        if same_kind && other.span == fact.span {
            return false;
        }

        match relation {
            JoinRelation::Before => fact.span.end <= other.span.start,
            JoinRelation::After => other.span.end <= fact.span.start,
            JoinRelation::SameLine => fact.line <= other.end_line && other.line <= fact.end_line,
            JoinRelation::Adjacent => {
                fact.end_line.checked_add(1) == Some(other.line) || other.end_line.checked_add(1) == Some(fact.line)
            }
            JoinRelation::Matching | JoinRelation::Within => false,
        }
    })
}

fn collect_matching_right_keys(
    right_fact: &str,
    on: &[String],
    rule_id: crate::Symbol,
    right_all: &[FactInstance],
    needed: &HashSet<&[String]>,
    errors: &mut Vec<EvalError>,
) -> HashSet<Vec<String>> {
    let mut matched = HashSet::new();
    let facts = right_all.iter().filter(|fact| fact.fact_name == right_fact);

    if on.len() == 2 && !META_FIELDS.contains(&on[0].as_str()) && !META_FIELDS.contains(&on[1].as_str()) {
        let (f0, f1) = (on[0].as_str(), on[1].as_str());
        let needed_pairs: HashSet<(&str, &str)> = needed.iter().map(|key| (key[0].as_str(), key[1].as_str())).collect();
        for fact in facts {
            match (fact.field(f0), fact.field(f1)) {
                (Some(Value::Str(a) | Value::IntText(a)), Some(Value::Str(b) | Value::IntText(b))) => {
                    if needed_pairs.contains(&(a.as_str(), b.as_str())) {
                        matched.insert(vec![a.clone(), b.clone()]);
                    }
                }
                _ => {
                    if let Some(key) = extract_key(fact, on, rule_id, errors)
                        && needed.contains(key.as_slice())
                    {
                        matched.insert(key);
                    }
                }
            }
        }

        return matched;
    }

    if on.len() == 1 && !META_FIELDS.contains(&on[0].as_str()) {
        let f0 = on[0].as_str();
        let needed_single: HashSet<&str> = needed.iter().map(|key| key[0].as_str()).collect();
        for fact in facts {
            match fact.field(f0) {
                Some(Value::Str(a) | Value::IntText(a)) => {
                    if needed_single.contains(a.as_str()) {
                        matched.insert(vec![a.clone()]);
                    }
                }
                _ => {
                    if let Some(key) = extract_key(fact, on, rule_id, errors)
                        && needed.contains(key.as_slice())
                    {
                        matched.insert(key);
                    }
                }
            }
        }

        return matched;
    }

    for fact in facts {
        if let Some(key) = extract_key(fact, on, rule_id, errors)
            && needed.contains(key.as_slice())
        {
            matched.insert(key);
        }
    }

    matched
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
                fact.file_path.to_string(),
                fact.span,
                rule_id,
                format!("missing join key field '{field}' on fact '{}'", fact.fact_name),
            ));
            continue;
        };

        key.push(match val {
            Value::Str(text) | Value::IntText(text) => text,
            Value::Int(num) => num.to_string(),
            Value::Bool(flag) => flag.to_string(),
        });
    }

    (key.len() == fields.len()).then_some(key)
}

fn build_template_values(fact: &FactInstance, parent: Option<&FactInstance>) -> BTreeMap<String, Value> {
    let mut values: BTreeMap<String, Value> = fact.fields_map();

    for meta in META_FIELDS {
        if let Some(val) = fact.get(meta) {
            values.insert(meta.to_string(), val);
        }
    }

    if let Some(outer) = parent {
        insert_parent_values(&mut values, outer);
    }

    values
}

pub(super) fn insert_parent_values(values: &mut BTreeMap<String, Value>, parent: &FactInstance) {
    for meta in META_FIELDS {
        if let Some(val) = parent.get(meta) {
            values.insert(format!("parent.{meta}"), val);
        }
    }

    for (key, val) in &parent.fields {
        values.insert(format!("parent.{key}"), val.clone());
    }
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
                sources.get(diagnostics[0].location.unwrap().source).path(),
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
    fn evaluate_joins_require_matching_renders_non_key_left_fields_in_message() {
        // Arrange.
        let def = r#"
source A from "**/*.env" {
  fact Variable match component:ident setting:ident name:ident
}

source B from "**/*.cfg" {
  fact Setting match component:ident setting:ident
}

error ENV_VAR_NOT_READ
  require A.Variable matching B.Setting on (component, setting)
  message "'{component}' doesn't read '{name}'."
"#;
        let files = [
            ("A", [("app.env", "billing db_host DB_HOST")].as_slice()),
            ("B", [("app.cfg", "billing other")].as_slice()),
        ];

        // Act.
        let (diagnostics, _) = run_join_def(def, &files);

        // Assert.
        assert_eq!(
            diagnostics.iter().map(|d| d.message.as_str()).collect::<Vec<_>>(),
            vec!["'billing' doesn't read 'DB_HOST'."]
        );
    }

    #[test]
    fn evaluate_joins_require_matching_renders_non_key_left_fields_in_why() {
        // Arrange.
        let def = r#"
source A from "**/*.env" {
  fact Variable match component:ident setting:ident name:ident
}

source B from "**/*.cfg" {
  fact Setting match component:ident setting:ident
}

error ENV_VAR_NOT_READ
  require A.Variable matching B.Setting on (component, setting)
  message "Unused env var."
  why "Read '{name}' for '{component}.{setting}'."
"#;
        let files = [
            ("A", [("app.env", "billing db_host DB_HOST")].as_slice()),
            ("B", [("app.cfg", "billing other")].as_slice()),
        ];

        // Act.
        let (diagnostics, _) = run_join_def(def, &files);

        // Assert.
        assert_eq!(
            diagnostics.iter().map(|d| d.why.as_deref()).collect::<Vec<_>>(),
            vec![Some("Read 'DB_HOST' for 'billing.db_host'.")]
        );
    }

    #[test]
    fn evaluate_joins_forbid_matching_renders_non_key_left_fields_in_message() {
        // Arrange.
        let def = r#"
source Api from "**/*.api" {
  fact Endpoint match verb:ident path:ident owner:ident
}

source Blocked from "**/*.block" {
  fact Denied match verb:ident path:ident
}

error BLOCKED_ENDPOINT
  forbid Api.Endpoint matching Blocked.Denied on (verb, path)
  message "'{verb} {path}' (owned by {owner}) is blocked."
"#;
        let files = [
            ("Api", [("routes.api", "GET users core")].as_slice()),
            ("Blocked", [("deny.block", "GET users")].as_slice()),
        ];

        // Act.
        let (diagnostics, _) = run_join_def(def, &files);

        // Assert.
        assert_eq!(
            diagnostics.iter().map(|d| d.message.as_str()).collect::<Vec<_>>(),
            vec!["'GET users' (owned by core) is blocked."]
        );
    }

    #[test]
    fn evaluate_joins_matching_rejects_unknown_placeholder_with_message_span() {
        // Arrange.
        let def = r#"
source A from "**/*.env" {
  fact Variable match component:ident setting:ident name:ident
}

source B from "**/*.cfg" {
  fact Setting match component:ident setting:ident
}

error ENV_VAR_NOT_READ
  require A.Variable matching B.Setting on (component, setting)
  message "'{component}' doesn't read '{missing}'."
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();

        // Act.
        let err = lower_join_rules(&parsed.join_rules, &plans, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(err.message, "unknown placeholder '{missing}' in message template");
        assert_eq!(err.span.slice(def), r#""'{component}' doesn't read '{missing}'.""#);
    }

    #[test]
    fn evaluate_joins_matching_rejects_parent_placeholder() {
        // Arrange.
        let def = r#"
source A from "**/*.env" {
  fact Variable match component:ident setting:ident name:ident
}

source B from "**/*.cfg" {
  fact Setting match component:ident setting:ident
}

error ENV_VAR_NOT_READ
  require A.Variable matching B.Setting on (component, setting)
  message "'{parent.setting}'."
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();

        // Act.
        let err = lower_join_rules(&parsed.join_rules, &plans, &mut interner).unwrap_err();

        // Assert.
        assert_eq!(
            err.message,
            "unknown placeholder '{parent.setting}' in message template"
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

    #[test]
    fn evaluate_joins_forbid_within_exposes_parent_fields_in_message() {
        // Arrange.
        let def = r#"
source Rego from "**/*.rego" {
  fact AllowRule match name:ident braces
  fact SharedUse match "shared" "." field:ident
}

warn SHARED_IN_ALLOW
  forbid Rego.SharedUse within Rego.AllowRule
  message "shared.{field} in {parent.name} (line {parent.line})."
"#;
        let files = [("Rego", [("a.rego", "rule { shared.x }")].as_slice())];

        // Act.
        let (diagnostics, _) = run_join_def(def, &files);

        // Assert.
        assert_eq!(
            diagnostics.iter().map(|d| d.message.as_str()).collect::<Vec<_>>(),
            vec!["shared.x in rule (line 1)."]
        );
    }

    #[test]
    fn evaluate_joins_forbid_within_picks_innermost_enclosing_parent() {
        // Arrange.
        let def = r#"
source Code from "**/*.code" {
  fact Block match name:ident braces
  fact Target match "boom"
}

warn IN_BLOCK
  forbid Code.Target within Code.Block
  message "{parent.name}"
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();
        let joins = lower_join_rules(&parsed.join_rules, &plans, &mut interner).unwrap();
        let mut sources = SourceTable::new();
        let id = sources.add("a.code", "outer { inner { boom } }");
        let block = |name: &str, start, end| crate::FactInstance {
            fact_name: "Block".to_string(),
            source_id: id,
            file_path: "a.code".into(),
            file_dir: "".into(),
            file_name: "a.code".into(),
            file_ext: "code".into(),
            line: 1,
            end_line: 1,
            span: crate::Span::new(start, end),
            fields: vec![("name".to_string(), crate::Value::Str(name.to_string()))],
        };
        let target = crate::FactInstance {
            fact_name: "Target".to_string(),
            source_id: id,
            file_path: "a.code".into(),
            file_dir: "".into(),
            file_name: "a.code".into(),
            file_ext: "code".into(),
            line: 1,
            end_line: 1,
            span: crate::Span::new(16, 20),
            fields: Vec::new(),
        };
        let facts_by_source = BTreeMap::from([(
            "Code".to_string(),
            vec![block("outer", 0, 24), block("inner", 8, 22), target],
        )]);

        // Act.
        let diagnostics = evaluate_joins(&joins, &facts_by_source).unwrap();

        // Assert.
        assert_eq!(
            diagnostics.iter().map(|d| d.message.as_str()).collect::<Vec<_>>(),
            vec!["inner"]
        );
    }

    #[test]
    fn evaluate_joins_forbid_within_unless_parent_condition_skips_match() {
        // Arrange.
        let def = r#"
source Code from "**/*.code" {
  fact Block match name:ident braces
  fact Target match "boom"
}

warn IN_BLOCK
  forbid Code.Target within Code.Block
  unless parent.name == "allowed"
  message "{parent.name}"
"#;
        let files = [("Code", [("a.code", "allowed { boom }\nblocked { boom }")].as_slice())];

        // Act.
        let (diagnostics, _) = run_join_def(def, &files);

        // Assert.
        assert_eq!(
            diagnostics.iter().map(|d| d.message.as_str()).collect::<Vec<_>>(),
            vec!["blocked"]
        );
    }

    #[test]
    fn evaluate_joins_require_within_rejects_parent_placeholder() {
        // Arrange.
        let def = r#"
source Rego from "**/*.rego" {
  fact AllowRule match "allow" braces
  fact SharedUse match "shared"
}

warn OUTSIDE
  require Rego.SharedUse within Rego.AllowRule
  message "{parent.line}"
"#;
        let parsed = parse_definition_file(def).unwrap();
        let mut interner = Interner::new();
        let plans: Vec<_> = parsed
            .all_sources()
            .map(|src| lower_source(src, &mut interner).unwrap())
            .collect();

        // Act.
        let err = lower_join_rules(&parsed.join_rules, &plans, &mut interner).unwrap_err();

        // Assert.
        assert!(err.message.contains("parent.line"));
    }

    #[test]
    fn evaluate_joins_require_before_reports_fact_not_preceding_target() {
        // Arrange.
        let def = r#"
source Code from "**/*.code" {
  fact Use match "use" name:ident
  fact Init match "init"
}

error USE_BEFORE_INIT
  require Code.Use before Code.Init
  message "{name}"
"#;
        let files = [("Code", [("a.code", "use first\ninit\nuse second")].as_slice())];

        // Act.
        let (diagnostics, _) = run_join_def(def, &files);

        // Assert.
        assert_eq!(
            diagnostics.iter().map(|d| d.message.as_str()).collect::<Vec<_>>(),
            vec!["second"]
        );
    }

    #[test]
    fn evaluate_joins_require_after_reports_fact_not_following_target() {
        // Arrange.
        let def = r#"
source Code from "**/*.code" {
  fact Import match "import"
  fact Use match "use" name:ident
}

error USE_WITHOUT_IMPORT
  require Code.Use after Code.Import
  message "{name}"
"#;
        let files = [("Code", [("a.code", "use early\nimport\nuse late")].as_slice())];

        // Act.
        let (diagnostics, _) = run_join_def(def, &files);

        // Assert.
        assert_eq!(
            diagnostics.iter().map(|d| d.message.as_str()).collect::<Vec<_>>(),
            vec!["early"]
        );
    }

    #[test]
    fn evaluate_joins_same_line_as_matches_overlapping_multiline_fact() {
        // Arrange.
        let def = r#"
source Code from "**/*.code" {
  fact Block match "block" braces
  fact Marker match "mark" name:ident
}

warn ON_BLOCK_LINE
  forbid Code.Marker same line as Code.Block
  message "{name}"
"#;
        let files = [("Code", [("a.code", "block {\n  x\n} mark end\nmark other")].as_slice())];

        // Act.
        let (diagnostics, _) = run_join_def(def, &files);

        // Assert.
        assert_eq!(
            diagnostics.iter().map(|d| d.message.as_str()).collect::<Vec<_>>(),
            vec!["end"]
        );
    }

    #[test]
    fn evaluate_joins_adjacent_to_matches_neighboring_line_only() {
        // Arrange.
        let def = r#"
source Code from "**/*.code" {
  fact Allow match "allow"
  fact Call match "call" name:ident
}

warn NEAR_ALLOW
  forbid Code.Call adjacent to Code.Allow
  message "{name}"
"#;
        let files = [(
            "Code",
            [("a.code", "call same allow\ncall next\n\ncall far")].as_slice(),
        )];

        // Act.
        let (diagnostics, _) = run_join_def(def, &files);

        // Assert.
        assert_eq!(
            diagnostics.iter().map(|d| d.message.as_str()).collect::<Vec<_>>(),
            vec!["next"]
        );
    }

    #[test]
    fn evaluate_joins_unless_within_skips_left_fact_inside_block() {
        // Arrange.
        let def = r#"
source Code from "**/*.code" {
  fact Item match "item" name:ident
  fact Scope match "scope" braces
}

source Ref from "**/*.ref" {
  fact Entry match name:ident
}

error MISSING_ENTRY
  require Code.Item matching Ref.Entry on (name)
  unless within Code.Scope
  message "{name}"
"#;
        let files = [
            ("Code", [("a.code", "scope { item inside }\nitem outside")].as_slice()),
            ("Ref", [("a.ref", "other")].as_slice()),
        ];

        // Act.
        let (diagnostics, _) = run_join_def(def, &files);

        // Assert.
        assert_eq!(
            diagnostics.iter().map(|d| d.message.as_str()).collect::<Vec<_>>(),
            vec!["outside"]
        );
    }

    #[test]
    fn evaluate_joins_unless_adjacent_to_skips_left_fact_next_to_marker() {
        // Arrange.
        let def = r#"
source Code from "**/*.code" {
  fact Item match "item" name:ident
  fact Allow match "allow"
}

source Ref from "**/*.ref" {
  fact Entry match name:ident
}

error MISSING_ENTRY
  require Code.Item matching Ref.Entry on (name)
  unless adjacent to Code.Allow
  message "{name}"
"#;
        let files = [
            ("Code", [("a.code", "allow\nitem waived\nitem flagged")].as_slice()),
            ("Ref", [("a.ref", "other")].as_slice()),
        ];

        // Act.
        let (diagnostics, _) = run_join_def(def, &files);

        // Assert.
        assert_eq!(
            diagnostics.iter().map(|d| d.message.as_str()).collect::<Vec<_>>(),
            vec!["flagged"]
        );
    }

    #[test]
    fn evaluate_joins_unless_same_line_as_skips_left_fact_on_overlapping_line() {
        // Arrange.
        let def = r#"
source Code from "**/*.code" {
  fact Item match "item" name:ident
  fact Allow match "allow" braces
}

source Ref from "**/*.ref" {
  fact Entry match name:ident
}

error MISSING_ENTRY
  require Code.Item matching Ref.Entry on (name)
  unless same line as Code.Allow
  message "{name}"
"#;
        let files = [
            (
                "Code",
                [("a.code", "allow {\n  x\n} item waived\nitem flagged")].as_slice(),
            ),
            ("Ref", [("a.ref", "other")].as_slice()),
        ];

        // Act.
        let (diagnostics, _) = run_join_def(def, &files);

        // Assert.
        assert_eq!(
            diagnostics.iter().map(|d| d.message.as_str()).collect::<Vec<_>>(),
            vec!["flagged"]
        );
    }

    #[test]
    fn evaluate_joins_unless_field_named_within_parses_as_condition() {
        // Arrange.
        let def = r#"
source Code from "**/*.code" {
  fact Item match within:ident name:ident
}

source Ref from "**/*.ref" {
  fact Entry match name:ident
}

error MISSING_ENTRY
  require Code.Item matching Ref.Entry on (name)
  unless within == "ok"
  message "{name}"
"#;
        let files = [
            ("Code", [("a.code", "ok first; no second")].as_slice()),
            ("Ref", [("a.ref", "other")].as_slice()),
        ];

        // Act.
        let (diagnostics, _) = run_join_def(def, &files);

        // Assert.
        assert_eq!(
            diagnostics.iter().map(|d| d.message.as_str()).collect::<Vec<_>>(),
            vec!["second"]
        );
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
